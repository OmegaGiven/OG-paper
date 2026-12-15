// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// Copyright (c) 2026 OmegaGiven and contributors

//! GPU renderer: canvas strokes (from data textures) plus the egui UI on top.
//!
//! Stroke records and points live in data textures rather than storage
//! buffers, so the same code runs on WebGL2 / GLES as well as WebGPU, Vulkan,
//! Metal and DX12.

use std::collections::HashMap;
use std::sync::Arc;

use ogpaper_core::{Brush, Dash, DrawList, Scene, StrokeInst, TileInst};
use winit::window::Window;

/// Segments per instance; must match MAX_SEG in the shader.
const MAX_SEG: usize = 15;
/// Room for strokes added while drawing, before textures are rebuilt.
const HEADROOM_STROKES: usize = 16_384;
const HEADROOM_POINTS: usize = 1 << 19;
/// Points reserved at the end of the point texture for the wet stroke.
pub const WET_PTS: usize = 8192;
const TEX_W_MAX: u32 = 8192;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Globals {
    viewport: [f32; 2],
    tex_w: u32,
    _pad: u32,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct StrokeRec {
    start: u32,
    len_brush: u32,
    width: f32,
    color: u32,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct InstGpu {
    stroke: u32,
    first: u32,
    ox: f32,
    oy: f32,
    scale: f32,
    _pad: u32,
}

/// The stroke being drawn: screen-pixel points with pressure.
pub struct Wet<'a> {
    pub pts: &'a [[f32; 3]],
    pub width_px: f32,
    pub color: u32,
    pub brush: Brush,
    pub dash: Dash,
    /// Brush engine strokes: their parameters.
    pub params: Option<ogpaper_core::BrushParams>,
}

/// One brush-engine stamp for the GPU (see `dab.wgsl`).
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct DabGpu {
    /// x, y (px), size (px), angle.
    psa: [f32; 4],
    /// aspect, hardness, grain, rand.
    misc: [f32; 4],
    /// texture x, y (stroke widths), widths per px, pattern scale.
    tex: [f32; 4],
    /// color, tip, pattern, flags.
    ids: [u32; 4],
}

/// Strokes thinner than this on screen (px) draw as plain lines.
const DAB_MIN_PX: f32 = 1.5;

fn dab_gpu(
    d: &ogpaper_core::Dab,
    p: &ogpaper_core::BrushParams,
    ox: f32,
    oy: f32,
    scale: f32,
    width: f32,
) -> DabGpu {
    let wpx = (width * scale).max(1e-6);
    DabGpu {
        psa: [ox + d.x * scale, oy + d.y * scale, d.size * scale, d.angle],
        misc: [p.aspect, p.hardness, p.grain, d.rand],
        tex: [
            d.x / width.max(1e-12),
            d.y / width.max(1e-12),
            1.0 / wpx,
            p.pattern_scale,
        ],
        ids: [d.color, p.tip as u32, p.pattern as u32, 0],
    }
}

/// What interrupts a run of ink in draw order.
/// One draw in a frame, in order. Portals nest: each draws its window
/// while raising the stencil (MaskIn), its view at the raised value, then
/// lowers it again (MaskOut), so everything is clipped to its window.
#[derive(Clone, Copy, Debug)]
enum Op {
    Tiles(u32, u32),
    /// Ink instances a..b.
    Ink(u32, u32),
    /// Highlighter instances a..b.
    Hl(u32, u32),
    /// Picture number k.
    Pic(usize),
    /// Dab instances a..b.
    Dabs(u32, u32),
    /// A portal's window (ink instance i): drawn, stencil raised.
    MaskIn(u32),
    /// The same window again: stencil lowered, nothing drawn.
    MaskOut(u32),
    /// Draw only where the stencil holds this (the portal depth).
    Ref(u32),
    /// What follows, up to `LayerEnd`, is layer k, drawn on its own and
    /// then laid over the frame (see `Renderer::layer_fx`).
    LayerBegin(i32),
    LayerEnd,
}

/// How each layer drawn on its own is laid over the frame.
struct LayerPlan {
    /// Off-screen texture it is drawn into (0 holds clipping masks).
    slot: usize,
    /// Not drawn at all (clipped to a layer with nothing on screen).
    skip: bool,
    blend: crate::layers::Blend,
    /// opacity, clipped, darken, unused (see layer.wgsl).
    params: [f32; 4],
}

/// The views shown through portals this frame (see `portal`). Layer 0 is
/// the canvas itself; layer k+1 is `layers[k]`.
#[derive(Default)]
pub struct Portals {
    pub layers: Vec<PortalLayer>,
    /// (layer, index in its draw list of a portal's window) -> the layer
    /// (index into `layers`) seen through it.
    pub child: HashMap<(usize, usize), usize>,
}

/// One portal's view: what to draw, in px from `offset` (screen px).
pub struct PortalLayer {
    pub draw: DrawList,
    pub offset: [f32; 2],
}

const STENCIL: wgpu::TextureFormat = wgpu::TextureFormat::Stencil8;

/// Stencil test `compare` against the reference; `pass` on success.
fn stencil(
    compare: wgpu::CompareFunction,
    pass: wgpu::StencilOperation,
) -> wgpu::DepthStencilState {
    let face = wgpu::StencilFaceState {
        compare,
        fail_op: wgpu::StencilOperation::Keep,
        depth_fail_op: wgpu::StencilOperation::Keep,
        pass_op: pass,
    };
    wgpu::DepthStencilState {
        format: STENCIL,
        depth_write_enabled: None,
        depth_compare: None,
        stencil: wgpu::StencilState {
            front: face,
            back: face,
            read_mask: 0xff,
            write_mask: 0xff,
        },
        bias: wgpu::DepthBiasState::default(),
    }
}

/// Content: drawn where the stencil equals the current portal depth.
/// Laying a premultiplied layer over the frame with blend mode `b`.
fn layer_blend(b: crate::layers::Blend) -> wgpu::BlendState {
    use crate::layers::Blend;
    use wgpu::{BlendComponent as C, BlendFactor as F, BlendOperation as O};
    let alpha = C {
        src_factor: F::One,
        dst_factor: F::OneMinusSrcAlpha,
        operation: O::Add,
    };
    let c = |src_factor, dst_factor, operation| C {
        src_factor,
        dst_factor,
        operation,
    };
    let color = match b {
        Blend::Normal => c(F::One, F::OneMinusSrcAlpha, O::Add),
        Blend::Multiply => c(F::Dst, F::OneMinusSrcAlpha, O::Add),
        Blend::Screen => c(F::One, F::OneMinusSrc, O::Add),
        Blend::Add => c(F::One, F::One, O::Add),
        Blend::Darken => c(F::One, F::One, O::Min),
        Blend::Lighten => c(F::One, F::One, O::Max),
    };
    wgpu::BlendState { color, alpha }
}

fn clipped() -> Option<wgpu::DepthStencilState> {
    Some(stencil(
        wgpu::CompareFunction::Equal,
        wgpu::StencilOperation::Keep,
    ))
}

/// egui output for this frame.
pub struct UiPaint {
    pub prims: Vec<egui::ClippedPrimitive>,
    pub textures: egui::TexturesDelta,
    pub pixels_per_point: f32,
}

/// Top byte of `len_brush`: brush in bits 0-3, dash pattern in bits 4-5.
fn rec(start: u32, len: u32, brush: Brush, dash: Dash, width: f32, color: u32) -> StrokeRec {
    let kind = brush as u32 | (dash as u32) << 4;
    StrokeRec {
        start,
        len_brush: len.min(0xFF_FFFF) | (kind << 24),
        width,
        color,
    }
}

fn as_bytes<T>(v: &[T]) -> &[u8] {
    // Safety: only used for #[repr(C)] plain-old-data instance structs.
    unsafe { std::slice::from_raw_parts(v.as_ptr() as *const u8, std::mem::size_of_val(v)) }
}

/// A 1-D array stored row-major in a `w`-wide 2-D texture.
struct DataTex {
    w: u32,
    tex: wgpu::Texture,
    view: wgpu::TextureView,
    cap: usize,
    texel: usize,
}

impl DataTex {
    fn new(
        device: &wgpu::Device,
        label: &str,
        format: wgpu::TextureFormat,
        texel: usize,
        min_cap: usize,
    ) -> Self {
        let max = device.limits().max_texture_dimension_2d;
        let w = max.min(TEX_W_MAX);
        let mut rows = min_cap.div_ceil(w as usize).max(1);
        if rows > max as usize {
            log::error!("{label}: {min_cap} elements exceed one {w}x{max} texture");
            rows = max as usize;
        }
        let tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d {
                width: w,
                height: rows as u32,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
        Self {
            w,
            tex,
            view,
            cap: rows * w as usize,
            texel,
        }
    }

    /// Write `data` (whole texels) starting at element `start`.
    fn write(&self, queue: &wgpu::Queue, start: usize, data: &[u8]) {
        let t = self.texel;
        let n = data.len() / t;
        let w = self.w as usize;
        let mut i = 0;
        while i < n {
            let idx = start + i;
            let (x, y) = (idx % w, idx / w);
            let (width, rows) = if x == 0 && n - i >= w {
                (w, (n - i) / w)
            } else {
                ((w - x).min(n - i), 1)
            };
            let count = width * rows;
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &self.tex,
                    mip_level: 0,
                    origin: wgpu::Origin3d {
                        x: x as u32,
                        y: y as u32,
                        z: 0,
                    },
                    aspect: wgpu::TextureAspect::All,
                },
                &data[i * t..(i + count) * t],
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some((width * t) as u32),
                    rows_per_image: Some(rows as u32),
                },
                wgpu::Extent3d {
                    width: width as u32,
                    height: rows as u32,
                    depth_or_array_layers: 1,
                },
            );
            i += count;
        }
    }
}

/// The background grid for one frame (see `grid.wgsl`).
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable, Default, Debug)]
pub struct GridGpu {
    pub origin: [f32; 2],
    pub fine: f32,
    pub target: f32,
    pub mode: u32,
    pub _a: f32,
    pub ppp: f32,
    pub _b: f32,
}

/// The size to draw at: the window's, except on iOS, where winit's window
/// size is only the safe area (without the notch and status bar) while the
/// screen layer drawn into is the whole screen.
pub(crate) fn surface_size(window: &Window) -> winit::dpi::PhysicalSize<u32> {
    #[cfg(target_os = "ios")]
    {
        window.outer_size()
    }
    #[cfg(not(target_os = "ios"))]
    {
        window.inner_size()
    }
}

pub struct Renderer {
    /// UI textures the GPU has had (the launch log's proof the UI can draw).
    ui_textures: usize,
    /// Frames still to lose on purpose (`OGP_TEST_DROP_FRAMES`: tests what
    /// a window that isn't ready yet does, as on macOS at launch).
    #[cfg(not(target_arch = "wasm32"))]
    drop_frames: u32,
    /// Background grid to draw under the ink this frame, if any.
    pub grid: Option<GridGpu>,
    /// Dark mode: the frame is drawn off screen, then flipped onto it.
    pub dark: bool,
    flip_pipe: wgpu::RenderPipeline,
    flip_bgl: wgpu::BindGroupLayout,
    /// The off-screen frame (its size) and its bind group, made on demand.
    flip_tex: Option<(wgpu::Texture, wgpu::BindGroup, [u32; 2])>,
    grid_pipe: wgpu::RenderPipeline,
    grid_buf: wgpu::Buffer,
    grid_bind: wgpu::BindGroup,
    instance: wgpu::Instance,
    device: wgpu::Device,
    queue: wgpu::Queue,
    surface: Option<wgpu::Surface<'static>>,
    pub config: wgpu::SurfaceConfiguration,
    globals: wgpu::Buffer,
    strokes: DataTex,
    points: DataTex,
    stroke_len: usize,
    point_len: usize,
    bgl: wgpu::BindGroupLayout,
    bind: wgpu::BindGroup,
    ink_pipe: wgpu::RenderPipeline,
    hl_pipe: wgpu::RenderPipeline,
    /// Highlighter on a layer drawn on its own.
    hl_over: wgpu::RenderPipeline,
    /// Layers with an opacity, a blend mode or a clipping mask, this frame.
    pub layer_fx: HashMap<i32, crate::layers::FxDraw>,
    /// Laying a layer over the frame, one pipeline per blend mode.
    layer_pipes: Vec<wgpu::RenderPipeline>,
    layer_bgl: wgpu::BindGroupLayout,
    /// The two off-screen layer textures (their size), and bind groups:
    /// [layer 1 masked by 0, layer 0 masked by 1].
    layer_tex: Option<([wgpu::TextureView; 2], [wgpu::BindGroup; 2], [u32; 2])>,
    layer_inst: Growable,
    /// Portal windows: raise / lower the stencil.
    mask_in: wgpu::RenderPipeline,
    mask_out: wgpu::RenderPipeline,
    /// The stencil buffer (its size), made on demand.
    stencil_tex: Option<(wgpu::TextureView, [u32; 2])>,
    dab_pipe: wgpu::RenderPipeline,
    dabs: Growable,
    /// Dabs per brush-engine stroke, in its own units (made once).
    dab_cache: HashMap<u32, Vec<ogpaper_core::Dab>>,
    tile_pipe: wgpu::RenderPipeline,
    ink: Growable,
    hl: Growable,
    tiles: Growable,
    /// Pictures: pipeline, layout, sampler, quads, and a bind group per
    /// picture (`None`: it could not be decoded).
    img_pipe: wgpu::RenderPipeline,
    img_bgl: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    imgs: Growable,
    img_tex: HashMap<u64, Option<wgpu::BindGroup>>,
    egui: egui_wgpu::Renderer,
}

/// One picture quad: corners (screen px, clockwise from top-left), then
/// viewport size, opacity and padding.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct ImgInst {
    corners: [f32; 8],
    misc: [f32; 4],
    /// The part of the picture shown: u0, v0, u1, v1.
    crop: [f32; 4],
    /// Brightness, contrast, saturation, unused.
    adj: [f32; 4],
}

/// A vertex buffer that grows to fit.
struct Growable {
    label: &'static str,
    buf: wgpu::Buffer,
    cap: usize,
}

impl Growable {
    fn new(device: &wgpu::Device, label: &'static str, cap: usize) -> Self {
        Self {
            label,
            buf: vertex_buffer(device, label, cap),
            cap,
        }
    }

    fn upload(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, bytes: &[u8]) {
        if bytes.len() > self.cap {
            self.cap = bytes.len().next_power_of_two();
            self.buf = vertex_buffer(device, self.label, self.cap);
        }
        if !bytes.is_empty() {
            queue.write_buffer(&self.buf, 0, bytes);
        }
    }
}

fn vertex_buffer(device: &wgpu::Device, label: &str, bytes: usize) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size: bytes as u64,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

fn adapter_opts<'a, 'b>(
    surface: Option<&'a wgpu::Surface<'b>>,
) -> wgpu::RequestAdapterOptions<'a, 'b> {
    wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        compatible_surface: surface,
        force_fallback_adapter: false,
        apply_limit_buckets: false,
    }
}

/// Pick a backend. On the web, WebGPU only if it really yields an adapter,
/// else WebGL2 (a canvas can only ever hold one context type).
async fn pick(
    window: Arc<Window>,
) -> Result<(wgpu::Instance, wgpu::Surface<'static>, wgpu::Adapter), String> {
    #[cfg(target_arch = "wasm32")]
    {
        let base = wgpu::InstanceDescriptor::new_without_display_handle;
        let webgpu = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::BROWSER_WEBGPU,
            ..base()
        });
        if webgpu.request_adapter(&adapter_opts(None)).await.is_ok() {
            let s = webgpu
                .create_surface(window)
                .map_err(|e| format!("WebGPU surface: {e}"))?;
            if let Ok(a) = webgpu.request_adapter(&adapter_opts(Some(&s))).await {
                return Ok((webgpu, s, a));
            }
            return Err("WebGPU adapter vanished; reload the page.".into());
        }
        let gl = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::GL,
            ..base()
        });
        let s = gl
            .create_surface(window)
            .map_err(|e| format!("WebGL2 surface: {e}"))?;
        let a = gl
            .request_adapter(&adapter_opts(Some(&s)))
            .await
            .map_err(|_| "This browser offers neither WebGPU nor WebGL2.".to_string())?;
        Ok((gl, s, a))
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let instance =
            wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
        let s = instance
            .create_surface(window)
            .map_err(|e| format!("surface: {e}"))?;
        let a = instance
            .request_adapter(&adapter_opts(Some(&s)))
            .await
            .map_err(|e| format!("no GPU adapter: {e}"))?;
        Ok((instance, s, a))
    }
}

impl Renderer {
    pub async fn new(window: Arc<Window>) -> Result<Self, String> {
        let (instance, surface, adapter) = pick(window.clone()).await?;
        let info = adapter.get_info();
        log::info!("GPU: {} ({:?})", info.name, info.backend);
        let limits = wgpu::Limits::downlevel_webgl2_defaults().using_resolution(adapter.limits());
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("og-paper"),
                required_features: wgpu::Features::empty(),
                required_limits: limits,
                ..Default::default()
            })
            .await
            .map_err(|e| format!("device: {e}"))?;

        let size = surface_size(&window);
        let caps = surface.get_capabilities(&adapter);
        // Colors are sRGB bytes end to end (UI and ink alike), so use a surface
        // that stores them as-is rather than one that re-encodes to sRGB.
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| !f.is_srgb())
            .unwrap_or(caps.formats[0]);
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: size.width.max(1),
            height: size.height.max(1),
            present_mode: wgpu::PresentMode::AutoVsync,
            // macOS waits forever for a free drawable (wgpu turns the timeout
            // off), so keep a spare there.
            desired_maximum_frame_latency: if cfg!(target_os = "macos") { 2 } else { 1 },
            alpha_mode: caps.alpha_modes[0],
            view_formats: vec![],
            color_space: wgpu::SurfaceColorSpace::Auto,
        };
        surface.configure(&device, &config);

        let globals = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("globals"),
            size: std::mem::size_of::<Globals>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        // Fill polygons read their outline in the fragment stage too.
        let tex_entry = |binding, sample_type| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type,
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                tex_entry(1, wgpu::TextureSampleType::Uint),
                tex_entry(2, wgpu::TextureSampleType::Float { filterable: false }),
            ],
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("canvas"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shader.wgsl").into()),
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("canvas"),
            bind_group_layouts: &[Some(&bgl)],
            immediate_size: 0,
        });
        let over = wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING;
        let min = wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Min,
            },
            alpha: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Max,
            },
        };
        let stroke_attrs =
            wgpu::vertex_attr_array![0 => Uint32, 1 => Uint32, 2 => Float32x2, 3 => Float32];
        let tile_attrs = wgpu::vertex_attr_array![0 => Float32x4, 1 => Uint32x4, 2 => Uint32x4];
        let pipe = |vs: &str,
                    fs: &str,
                    blend: wgpu::BlendState,
                    stride: usize,
                    attrs: &[wgpu::VertexAttribute]| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(fs),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some(vs),
                    compilation_options: Default::default(),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: stride as u64,
                        step_mode: wgpu::VertexStepMode::Instance,
                        attributes: attrs,
                    })],
                },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: clipped(),
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(fs),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: Some(blend),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let inst = std::mem::size_of::<InstGpu>();
        let ink_pipe = pipe("vs_stroke", "fs_stroke", over, inst, &stroke_attrs);
        let hl_pipe = pipe("vs_stroke", "fs_highlight", min, inst, &stroke_attrs);
        let hl_over = pipe("vs_stroke", "fs_highlight_over", over, inst, &stroke_attrs);
        // Portal windows: the ink shader's fill, raising or lowering the stencil.
        let mask_pipe = |pass: wgpu::StencilOperation, writes: wgpu::ColorWrites| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("portal window"),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_stroke"),
                    compilation_options: Default::default(),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: inst as u64,
                        step_mode: wgpu::VertexStepMode::Instance,
                        attributes: &stroke_attrs,
                    })],
                },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: Some(stencil(wgpu::CompareFunction::Equal, pass)),
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs_stroke"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: Some(over),
                        write_mask: writes,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let mask_in = mask_pipe(
            wgpu::StencilOperation::IncrementClamp,
            wgpu::ColorWrites::ALL,
        );
        let mask_out = mask_pipe(
            wgpu::StencilOperation::DecrementClamp,
            wgpu::ColorWrites::empty(),
        );
        let tile_pipe = pipe(
            "vs_tile",
            "fs_tile",
            over,
            std::mem::size_of::<TileInst>(),
            &tile_attrs,
        );

        // Brush-engine dabs: their own shader, the canvas bind group.
        let dab_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("dabs"),
            source: wgpu::ShaderSource::Wgsl(include_str!("dab.wgsl").into()),
        });
        let dab_attrs =
            wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Float32x4, 3 => Uint32x4];
        let dab_pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("dabs"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &dab_shader,
                entry_point: Some("vs_dab"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<DabGpu>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &dab_attrs,
                })],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: clipped(),
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &dab_shader,
                entry_point: Some("fs_dab"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(over),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });

        let img_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("image bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let img_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("image"),
            source: wgpu::ShaderSource::Wgsl(include_str!("image.wgsl").into()),
        });
        let img_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("image"),
            bind_group_layouts: &[Some(&img_bgl)],
            immediate_size: 0,
        });
        let img_attrs = wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Float32x4, 3 => Float32x4, 4 => Float32x4];
        let img_pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("image"),
            layout: Some(&img_layout),
            vertex: wgpu::VertexState {
                module: &img_shader,
                entry_point: Some("vs_image"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<ImgInst>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &img_attrs,
                })],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: clipped(),
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &img_shader,
                entry_point: Some("fs_image"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(over),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("image"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });

        let (strokes, points) = upload_scene(&device, &queue, &Scene::new());
        let bind = make_bind(&device, &bgl, &globals, &strokes, &points);
        // Background grid: its own tiny pipeline with one uniform.
        let grid_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("grid"),
            size: std::mem::size_of::<GridGpu>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let grid_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("grid"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let grid_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("grid"),
            layout: &grid_bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: grid_buf.as_entire_binding(),
            }],
        });
        let grid_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("grid"),
            source: wgpu::ShaderSource::Wgsl(include_str!("grid.wgsl").into()),
        });
        let grid_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("grid"),
            bind_group_layouts: &[Some(&grid_bgl)],
            immediate_size: 0,
        });
        let grid_pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("grid"),
            layout: Some(&grid_layout),
            vertex: wgpu::VertexState {
                module: &grid_shader,
                entry_point: Some("vs_grid"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: clipped(),
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &grid_shader,
                entry_point: Some("fs_grid"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        // Dark mode's flip pass: reads the off-screen frame texel by texel.
        let flip_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("flip"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            }],
        });
        let flip_src = format!(
            "const SRGB: bool = {};\n{}",
            format.is_srgb(),
            include_str!("flip.wgsl")
        );
        let flip_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("flip"),
            source: wgpu::ShaderSource::Wgsl(flip_src.into()),
        });
        let flip_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("flip"),
            bind_group_layouts: &[Some(&flip_bgl)],
            immediate_size: 0,
        });
        let flip_pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("flip"),
            layout: Some(&flip_layout),
            vertex: wgpu::VertexState {
                module: &flip_shader,
                entry_point: Some("vs_flip"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &flip_shader,
                entry_point: Some("fs_flip"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        // Layers drawn on their own, laid over the frame.
        let layer_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("layer"),
            entries: &[0, 1].map(|binding| wgpu::BindGroupLayoutEntry {
                binding,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            }),
        });
        let layer_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("layer"),
            source: wgpu::ShaderSource::Wgsl(include_str!("layer.wgsl").into()),
        });
        let layer_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("layer"),
            bind_group_layouts: &[Some(&layer_bgl)],
            immediate_size: 0,
        });
        let layer_attrs = wgpu::vertex_attr_array![0 => Float32x4];
        let layer_pipes = crate::layers::Blend::ALL
            .iter()
            .map(|b| {
                device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some(b.key()),
                    layout: Some(&layer_layout),
                    vertex: wgpu::VertexState {
                        module: &layer_shader,
                        entry_point: Some("vs_layer"),
                        compilation_options: Default::default(),
                        buffers: &[Some(wgpu::VertexBufferLayout {
                            array_stride: 16,
                            step_mode: wgpu::VertexStepMode::Instance,
                            attributes: &layer_attrs,
                        })],
                    },
                    primitive: wgpu::PrimitiveState::default(),
                    depth_stencil: Some(stencil(
                        wgpu::CompareFunction::Always,
                        wgpu::StencilOperation::Keep,
                    )),
                    multisample: wgpu::MultisampleState::default(),
                    fragment: Some(wgpu::FragmentState {
                        module: &layer_shader,
                        entry_point: Some("fs_layer"),
                        compilation_options: Default::default(),
                        targets: &[Some(wgpu::ColorTargetState {
                            format,
                            blend: Some(layer_blend(*b)),
                            write_mask: wgpu::ColorWrites::ALL,
                        })],
                    }),
                    multiview_mask: None,
                    cache: None,
                })
            })
            .collect();
        let layer_inst = Growable::new(&device, "layers", 1 << 10);
        let egui = egui_wgpu::Renderer::new(&device, format, egui_wgpu::RendererOptions::default());
        Ok(Self {
            grid: None,
            dark: false,
            flip_pipe,
            flip_bgl,
            flip_tex: None,
            grid_pipe,
            grid_buf,
            grid_bind,
            instance,
            ink: Growable::new(&device, "ink", 1 << 16),
            hl: Growable::new(&device, "highlight", 1 << 14),
            tiles: Growable::new(&device, "tiles", 1 << 14),
            imgs: Growable::new(&device, "images", 1 << 12),
            img_pipe,
            dab_pipe,
            dabs: Growable::new(&device, "dabs", 1024 * std::mem::size_of::<DabGpu>()),
            dab_cache: HashMap::new(),
            img_bgl,
            sampler,
            img_tex: HashMap::new(),
            device,
            queue,
            surface: Some(surface),
            config,
            globals,
            strokes,
            points,
            stroke_len: 0,
            point_len: 0,
            bgl,
            bind,
            ink_pipe,
            hl_pipe,
            hl_over,
            layer_fx: HashMap::new(),
            layer_pipes,
            layer_bgl,
            layer_tex: None,
            layer_inst,
            mask_in,
            mask_out,
            stencil_tex: None,
            tile_pipe,
            egui,
            ui_textures: 0,
            #[cfg(not(target_arch = "wasm32"))]
            drop_frames: std::env::var("OGP_TEST_DROP_FRAMES")
                .ok()
                .and_then(|n| n.parse().ok())
                .unwrap_or(0),
        })
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn ui_textures(&self) -> usize {
        self.ui_textures
    }

    /// The frame to draw on, if the system has one for us now.
    fn next_frame(&mut self) -> Option<wgpu::SurfaceTexture> {
        #[cfg(not(target_arch = "wasm32"))]
        if self.drop_frames > 0 {
            self.drop_frames -= 1;
            crate::launch::dropped("test");
            return None;
        }
        let Some(surface) = &self.surface else {
            return None;
        };
        let why = match surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(f)
            | wgpu::CurrentSurfaceTexture::Suboptimal(f) => return Some(f),
            wgpu::CurrentSurfaceTexture::Outdated => {
                surface.configure(&self.device, &self.config);
                "outdated"
            }
            wgpu::CurrentSurfaceTexture::Lost => {
                surface.configure(&self.device, &self.config);
                "lost"
            }
            wgpu::CurrentSurfaceTexture::Occluded => "occluded",
            wgpu::CurrentSurfaceTexture::Timeout => "timeout",
            wgpu::CurrentSurfaceTexture::Validation => "validation",
        };
        log::info!("no frame: {why}");
        #[cfg(not(target_arch = "wasm32"))]
        crate::launch::dropped(why);
        None
    }

    pub fn max_texture_side(&self) -> usize {
        self.device.limits().max_texture_dimension_2d as usize
    }

    pub fn resume(&mut self, window: Arc<Window>) {
        if self.surface.is_none() {
            if let Ok(s) = self.instance.create_surface(window.clone()) {
                let size = surface_size(&window);
                self.config.width = size.width.max(1);
                self.config.height = size.height.max(1);
                s.configure(&self.device, &self.config);
                self.surface = Some(s);
            }
        }
    }

    pub fn suspend(&mut self) {
        self.surface = None;
    }

    pub fn resize(&mut self, w: u32, h: u32) {
        self.config.width = w.max(1);
        self.config.height = h.max(1);
        if let Some(s) = &self.surface {
            s.configure(&self.device, &self.config);
        }
    }

    /// Forget a picture's upload, or that it was missing (it just came in).
    pub fn forget_picture(&mut self, id: u64) {
        self.img_tex.remove(&id);
    }

    /// Replace everything on the GPU with `scene` (new/open).
    pub fn reset(&mut self, scene: &Scene) {
        self.img_tex.clear();
        self.stroke_len = 0;
        self.point_len = 0;
        self.rebuild(scene);
    }

    fn rebuild(&mut self, scene: &Scene) {
        let (s, p) = upload_scene(&self.device, &self.queue, scene);
        self.strokes = s;
        self.points = p;
        self.bind = make_bind(
            &self.device,
            &self.bgl,
            &self.globals,
            &self.strokes,
            &self.points,
        );
        self.stroke_len = scene.strokes.len();
        self.point_len = scene.points.len();
    }

    /// Re-upload the points of strokes whose points were changed in place
    /// (the live preview while moving, resizing or rotating a selection).
    pub fn update_points(&mut self, scene: &Scene, ids: &[u32]) {
        self.sync(scene);
        for id in ids {
            self.dab_cache.remove(id);
        }
        for &id in ids {
            let s = &scene.strokes[id as usize];
            let (a, b) = (s.start as usize, (s.start + s.len) as usize);
            if b <= self.point_len {
                self.points
                    .write(&self.queue, a, bytemuck::cast_slice(&scene.points[a..b]));
            }
        }
    }

    /// Upload strokes added to the scene since the last sync.
    pub fn sync(&mut self, scene: &Scene) {
        if scene.strokes.len() == self.stroke_len {
            return;
        }
        if scene.strokes.len() + 1 > self.strokes.cap
            || scene.points.len() + WET_PTS > self.points.cap
        {
            self.rebuild(scene);
            return;
        }
        let recs: Vec<StrokeRec> = scene.strokes[self.stroke_len..]
            .iter()
            .map(to_rec)
            .collect();
        self.strokes
            .write(&self.queue, self.stroke_len, bytemuck::cast_slice(&recs));
        self.points.write(
            &self.queue,
            self.point_len,
            bytemuck::cast_slice(&scene.points[self.point_len..]),
        );
        self.stroke_len = scene.strokes.len();
        self.point_len = scene.points.len();
    }

    /// Draw a frame. Returns false if no frame could be acquired (the caller
    /// should try again on the next redraw).
    pub fn render(
        &mut self,
        scene: &Scene,
        draw: &DrawList,
        objs: &crate::objects::Objects,
        portals: &Portals,
        wet: Option<Wet<'_>>,
        ui: UiPaint,
    ) -> bool {
        // egui sends each texture once, so they go to the GPU whether or not
        // this frame can be shown. macOS has no frame for a window it hasn't
        // put on screen yet, and the first one carries the font atlas: lost,
        // every part of the UI is skipped for good and the window stays empty.
        for (id, delta) in &ui.textures.set {
            for d in delta.iter() {
                self.egui.update_texture(&self.device, &self.queue, *id, d);
                self.ui_textures += usize::from(d.pos.is_none());
            }
        }
        let Some(frame) = self.next_frame() else {
            for id in &ui.textures.free {
                self.egui.free_texture(id);
            }
            return false;
        };
        let screen_view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        // Dark mode: draw into an off-screen frame of the same size and
        // format, flipped onto the screen at the end.
        let size = [self.config.width, self.config.height];
        if !self.dark {
            self.flip_tex = None;
        } else if self.flip_tex.as_ref().is_none_or(|t| t.2 != size) {
            let tex = self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("dark frame"),
                size: wgpu::Extent3d {
                    width: size[0],
                    height: size[1],
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: self.config.format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });
            let tv = tex.create_view(&wgpu::TextureViewDescriptor::default());
            let bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("flip"),
                layout: &self.flip_bgl,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&tv),
                }],
            });
            self.flip_tex = Some((tex, bind, size));
        }
        let view = match &self.flip_tex {
            Some((t, _, _)) => t.create_view(&wgpu::TextureViewDescriptor::default()),
            None => screen_view.clone(),
        };
        self.queue.write_buffer(
            &self.globals,
            0,
            bytemuck::bytes_of(&Globals {
                viewport: [self.config.width as f32, self.config.height as f32],
                tex_w: self.points.w,
                _pad: 0,
            }),
        );

        let (vw, vh) = (self.config.width as f32, self.config.height as f32);
        let mut bd = Build {
            scene,
            objs,
            portals,
            dab_cache: &mut self.dab_cache,
            vw,
            vh,
            ink: Vec::with_capacity(draw.strokes.len()),
            hl: Vec::new(),
            dabs: Vec::new(),
            pics: Vec::new(),
            tiles: Vec::new(),
            ops: Vec::new(),
            run: 0,
            hl_run: 0,
            fx: &self.layer_fx,
            open: None,
        };
        bd.layer(0, draw, [0.0, 0.0], 0);
        let Build {
            mut ink,
            mut hl,
            mut dabs,
            pics,
            tiles,
            mut ops,
            ..
        } = bd;
        let wet = wet.filter(|w| !w.pts.is_empty());
        // A brush-engine stroke being drawn: its dabs, in screen px, on top.
        let wet = match wet {
            Some(w) if w.brush == Brush::Dabs && w.params.is_some() => {
                let p = w.params.expect("params");
                let mut along = 0.0f32;
                let pts: Vec<[f32; 4]> = w
                    .pts
                    .iter()
                    .enumerate()
                    .map(|(i, q)| {
                        if i > 0 {
                            along += (q[0] - w.pts[i - 1][0]).hypot(q[1] - w.pts[i - 1][1]);
                        }
                        [q[0], q[1], q[2], along]
                    })
                    .collect();
                let a = dabs.len() as u32;
                let made = ogpaper_core::brush::dabs(&pts, w.width_px, w.color, &p);
                dabs.extend(
                    made.iter()
                        .map(|d| dab_gpu(d, &p, 0.0, 0.0, 1.0, w.width_px)),
                );
                ops.push(Op::Dabs(a, dabs.len() as u32));
                None
            }
            w => w,
        };
        if let Some(w) = wet {
            let n = w.pts.len().min(WET_PTS);
            let mut along = 0.0f32;
            let src = &w.pts[w.pts.len() - n..];
            let pts: Vec<[f32; 4]> = src
                .iter()
                .enumerate()
                .map(|(i, p)| {
                    if i > 0 {
                        along += (p[0] - src[i - 1][0]).hypot(p[1] - src[i - 1][1]);
                    }
                    [p[0], p[1], p[2], along]
                })
                .collect();
            let base = self.points.cap - WET_PTS;
            self.points
                .write(&self.queue, base, bytemuck::cast_slice(&pts));
            let slot = self.strokes.cap - 1;
            let r = rec(base as u32, n as u32, w.brush, w.dash, w.width_px, w.color);
            self.strokes
                .write(&self.queue, slot, bytemuck::bytes_of(&r));
            if w.brush == Brush::Highlighter {
                let a = hl.len() as u32;
                push_windows(&mut hl, slot as u32, n, 0.0, 0.0, 1.0);
                ops.push(Op::Hl(a, hl.len() as u32));
            } else {
                let a = ink.len() as u32;
                push_windows(&mut ink, slot as u32, n, 0.0, 0.0, 1.0);
                ops.push(Op::Ink(a, ink.len() as u32));
            }
        }
        self.ink
            .upload(&self.device, &self.queue, bytemuck::cast_slice(&ink));
        self.dabs
            .upload(&self.device, &self.queue, bytemuck::cast_slice(&dabs));
        self.hl
            .upload(&self.device, &self.queue, bytemuck::cast_slice(&hl));
        self.tiles
            .upload(&self.device, &self.queue, as_bytes(&tiles));
        for (id, _) in &pics {
            if !self.img_tex.contains_key(id) {
                let bind = objs.images.get(id).and_then(|a| self.picture(a));
                self.img_tex.insert(*id, bind);
            }
        }
        let quads: Vec<ImgInst> = pics.iter().map(|p| p.1).collect();
        self.imgs
            .upload(&self.device, &self.queue, bytemuck::cast_slice(&quads));
        if self.stencil_tex.as_ref().is_none_or(|t| t.1 != size) {
            let tex = self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("portal stencil"),
                size: wgpu::Extent3d {
                    width: size[0],
                    height: size[1],
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: STENCIL,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            });
            let v = tex.create_view(&wgpu::TextureViewDescriptor::default());
            self.stencil_tex = Some((v, size));
        }

        let screen = egui_wgpu::ScreenDescriptor {
            size_in_pixels: [self.config.width, self.config.height],
            pixels_per_point: ui.pixels_per_point,
        };
        let mut enc = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("frame"),
            });
        let extra =
            self.egui
                .update_buffers(&self.device, &self.queue, &mut enc, &ui.prims, &screen);
        // Layers drawn on their own: where each goes and how it is laid over.
        let plans = self.layer_plans(&ops);
        if !plans.is_empty() {
            self.layer_textures(size);
            let inst: Vec<[f32; 4]> = plans.iter().map(|p| p.params).collect();
            self.layer_inst
                .upload(&self.device, &self.queue, bytemuck::cast_slice(&inst));
        }
        let stencil_view = &self.stencil_tex.as_ref().expect("stencil").0;
        let stencil_clear = wgpu::RenderPassDepthStencilAttachment {
            view: stencil_view,
            depth_ops: None,
            stencil_ops: Some(wgpu::Operations {
                load: wgpu::LoadOp::Clear(0),
                store: wgpu::StoreOp::Discard,
            }),
        };
        let mut k = 0;
        let mut first = true;
        let mut plan = 0;
        // A layer drawn on its own, to lay over the frame next: its plan.
        let mut pending: Option<usize> = None;
        loop {
            {
                let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("main"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: if first {
                                wgpu::LoadOp::Clear(wgpu::Color {
                                    r: 0.96,
                                    g: 0.95,
                                    b: 0.92,
                                    a: 1.0,
                                })
                            } else {
                                wgpu::LoadOp::Load
                            },
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: Some(stencil_clear.clone()),
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                pass.set_stencil_reference(0);
                if first {
                    if let Some(grid) = self.grid {
                        self.queue
                            .write_buffer(&self.grid_buf, 0, bytemuck::bytes_of(&grid));
                        pass.set_pipeline(&self.grid_pipe);
                        pass.set_bind_group(0, &self.grid_bind, &[]);
                        pass.draw(0..3, 0..1);
                    }
                }
                first = false;
                if let Some(p) = pending.take() {
                    let pl = &plans[p];
                    let (_, binds, _) = self.layer_tex.as_ref().expect("layer textures");
                    pass.set_pipeline(&self.layer_pipes[pl.blend as usize]);
                    pass.set_bind_group(0, &binds[pl.slot ^ 1], &[]);
                    pass.set_vertex_buffer(0, self.layer_inst.buf.slice(..));
                    pass.draw(0..3, p as u32..p as u32 + 1);
                }
                while k < ops.len() && !matches!(ops[k], Op::LayerBegin(_)) {
                    self.draw_op(&mut pass, &ops[k], &pics, false);
                    k += 1;
                }
            }
            if k >= ops.len() {
                break;
            }
            // A layer on its own: into its texture, then laid over.
            k += 1;
            let pl = &plans[plan];
            let end = k + ops[k..]
                .iter()
                .position(|o| matches!(o, Op::LayerEnd))
                .unwrap_or(ops.len() - k);
            if !pl.skip {
                let (views, _, _) = self.layer_tex.as_ref().expect("layer textures");
                let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("layer"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &views[pl.slot],
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: Some(stencil_clear.clone()),
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                pass.set_stencil_reference(0);
                for op in &ops[k..end] {
                    self.draw_op(&mut pass, op, &pics, true);
                }
                pending = Some(plan);
            }
            plan += 1;
            k = (end + 1).min(ops.len());
            if k >= ops.len() && pending.is_none() {
                break;
            }
        }
        {
            // The UI on top, unclipped.
            let mut pass = enc
                .begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("ui"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                })
                .forget_lifetime();
            self.egui.render(&mut pass, &ui.prims, &screen);
        }
        if let Some((_, bind, _)) = &self.flip_tex {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("flip"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &screen_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.flip_pipe);
            pass.set_bind_group(0, bind, &[]);
            pass.draw(0..3, 0..1);
        }
        self.queue.submit(extra.into_iter().chain([enc.finish()]));
        self.queue.present(frame);
        for id in &ui.textures.free {
            self.egui.free_texture(id);
        }
        true
    }
}

impl Renderer {
    /// One draw of the frame's list into `pass` (`own`: a layer's own texture).
    fn draw_op(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        op: &Op,
        pics: &[(u64, ImgInst)],
        own: bool,
    ) {
        let segs = 0..(MAX_SEG * 6) as u32;
        match *op {
            Op::Tiles(a, b) if b > a => {
                pass.set_pipeline(&self.tile_pipe);
                pass.set_bind_group(0, &self.bind, &[]);
                pass.set_vertex_buffer(0, self.tiles.buf.slice(..));
                pass.draw(0..6, a..b);
            }
            Op::Ink(a, b) if b > a => {
                pass.set_pipeline(&self.ink_pipe);
                pass.set_bind_group(0, &self.bind, &[]);
                pass.set_vertex_buffer(0, self.ink.buf.slice(..));
                pass.draw(segs, a..b);
            }
            Op::Hl(a, b) if b > a => {
                pass.set_pipeline(if own { &self.hl_over } else { &self.hl_pipe });
                pass.set_bind_group(0, &self.bind, &[]);
                pass.set_vertex_buffer(0, self.hl.buf.slice(..));
                pass.draw(segs, a..b);
            }
            Op::Pic(k) => {
                if let Some(Some(bind)) = self.img_tex.get(&pics[k].0) {
                    pass.set_pipeline(&self.img_pipe);
                    pass.set_bind_group(0, bind, &[]);
                    pass.set_vertex_buffer(0, self.imgs.buf.slice(..));
                    pass.draw(0..6, k as u32..k as u32 + 1);
                }
            }
            Op::Dabs(a, b) if b > a => {
                pass.set_pipeline(&self.dab_pipe);
                pass.set_bind_group(0, &self.bind, &[]);
                pass.set_vertex_buffer(0, self.dabs.buf.slice(..));
                pass.draw(0..6, a..b);
            }
            Op::MaskIn(i) | Op::MaskOut(i) => {
                pass.set_pipeline(if matches!(op, Op::MaskIn(_)) {
                    &self.mask_in
                } else {
                    &self.mask_out
                });
                pass.set_bind_group(0, &self.bind, &[]);
                pass.set_vertex_buffer(0, self.ink.buf.slice(..));
                pass.draw(segs, i..i + 1);
            }
            Op::Ref(r) => pass.set_stencil_reference(r),
            _ => {}
        }
    }

    /// For each `LayerBegin` in `ops`, in order: its texture and how it is
    /// laid over. Masks (layers others are clipped to) go in texture 0.
    fn layer_plans(&self, ops: &[Op]) -> Vec<LayerPlan> {
        let masks: std::collections::HashSet<i32> =
            self.layer_fx.values().filter_map(|f| f.clip_to).collect();
        let mut in_mask = None;
        let mut out = Vec::new();
        for op in ops {
            let Op::LayerBegin(l) = *op else { continue };
            let Some(f) = self.layer_fx.get(&l) else {
                continue;
            };
            let slot = if masks.contains(&l) {
                in_mask = Some(l);
                0
            } else {
                1
            };
            let skip = f.clip_to.is_some_and(|b| in_mask != Some(b));
            out.push(LayerPlan {
                slot,
                skip,
                blend: f.fx.blend,
                params: [
                    f.fx.opacity,
                    f.clip_to.is_some() as u32 as f32,
                    (f.fx.blend == crate::layers::Blend::Darken) as u32 as f32,
                    0.0,
                ],
            });
        }
        out
    }

    /// The two off-screen layer textures at the frame's size.
    fn layer_textures(&mut self, size: [u32; 2]) {
        if self.layer_tex.as_ref().is_some_and(|t| t.2 == size) {
            return;
        }
        let views = [0, 1].map(|_| {
            self.device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some("layer"),
                    size: wgpu::Extent3d {
                        width: size[0],
                        height: size[1],
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: self.config.format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                        | wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                })
                .create_view(&wgpu::TextureViewDescriptor::default())
        });
        let bind = |a: usize, b: usize| {
            self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("layer"),
                layout: &self.layer_bgl,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&views[a]),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&views[b]),
                    },
                ],
            })
        };
        let binds = [bind(1, 0), bind(0, 1)];
        self.layer_tex = Some((views, binds, size));
    }
}

/// Gathers a frame's instances and draws, canvas and portals alike.
struct Build<'a> {
    scene: &'a Scene,
    objs: &'a crate::objects::Objects,
    portals: &'a Portals,
    dab_cache: &'a mut HashMap<u32, Vec<ogpaper_core::Dab>>,
    vw: f32,
    vh: f32,
    ink: Vec<InstGpu>,
    hl: Vec<InstGpu>,
    dabs: Vec<DabGpu>,
    /// Pictures in draw order: id and quad.
    pics: Vec<(u64, ImgInst)>,
    tiles: Vec<TileInst>,
    ops: Vec<Op>,
    /// First ink instance not yet in an op.
    run: usize,
    /// First highlighter instance not yet in an op.
    hl_run: usize,
    /// Layers drawn on their own, and the one open now.
    fx: &'a HashMap<i32, crate::layers::FxDraw>,
    open: Option<i32>,
}

impl Build<'_> {
    fn flush(&mut self) {
        if self.ink.len() > self.run {
            self.ops
                .push(Op::Ink(self.run as u32, self.ink.len() as u32));
        }
        self.run = self.ink.len();
    }

    /// Highlighter so far, drawn after the ink before it (under what follows).
    fn flush_hl(&mut self) {
        if self.hl.len() > self.hl_run {
            self.ops
                .push(Op::Hl(self.hl_run as u32, self.hl.len() as u32));
        }
        self.hl_run = self.hl.len();
    }

    /// The canvas's strokes from here on are on layer `want` drawn on its
    /// own (None: straight onto the frame).
    fn segment(&mut self, want: Option<i32>) {
        if want == self.open {
            return;
        }
        self.flush();
        self.flush_hl();
        if self.open.is_some() {
            self.ops.push(Op::LayerEnd);
        }
        if let Some(k) = want {
            self.ops.push(Op::LayerBegin(k));
        }
        self.open = want;
    }

    /// Layer `li` (its draw list, moved by `off` px) at portal depth `depth`.
    fn layer(&mut self, li: usize, draw: &DrawList, off: [f32; 2], depth: u32) {
        if !draw.tiles.is_empty() {
            let a = self.tiles.len() as u32;
            self.tiles.extend(draw.tiles.iter().map(|t| TileInst {
                x: t.x + off[0],
                y: t.y + off[1],
                ..*t
            }));
            self.ops.push(Op::Tiles(a, self.tiles.len() as u32));
        }
        let scene = self.scene;
        let objs = self.objs;
        for (k, i0) in draw.strokes.iter().enumerate() {
            let i = StrokeInst {
                ox: i0.ox + off[0],
                oy: i0.oy + off[1],
                ..*i0
            };
            let s = &scene.strokes[i.stroke as usize];
            if li == 0 && !self.fx.is_empty() {
                let l = ogpaper_core::layer_of(s.z);
                self.segment(self.fx.contains_key(&l).then_some(l));
            }
            if let Some(&child) = self.portals.child.get(&(li, k)) {
                // A portal: its window raises the stencil, its view draws
                // inside, then the window lowers it again.
                self.flush();
                self.flush_hl();
                let at = self.ink.len() as u32;
                push_windows(&mut self.ink, i.stroke, 1, i.ox, i.oy, i.scale);
                self.run = self.ink.len();
                self.ops.push(Op::MaskIn(at));
                self.ops.push(Op::Ref(depth + 1));
                let l = &self.portals.layers[child];
                self.layer(child + 1, &l.draw, l.offset, depth + 1);
                self.flush();
                self.ops.push(Op::MaskOut(at));
                self.ops.push(Op::Ref(depth));
                continue;
            }
            if s.brush == Brush::Dabs && s.width * i.scale >= DAB_MIN_PX {
                if let Some(p) = scene.brush_of(i.stroke) {
                    let cached = self.dab_cache.entry(i.stroke).or_insert_with(|| {
                        ogpaper_core::brush::dabs(
                            scene.stroke_points(i.stroke),
                            s.width,
                            s.color,
                            &p,
                        )
                    });
                    let a = self.dabs.len() as u32;
                    self.dabs.extend(
                        cached
                            .iter()
                            .map(|d| dab_gpu(d, &p, i.ox, i.oy, i.scale, s.width)),
                    );
                    let b = self.dabs.len() as u32;
                    self.flush();
                    match self.ops.last_mut() {
                        // Next to the last dabs with no ink between: one run.
                        Some(Op::Dabs(_, e)) if *e == a => *e = b,
                        _ => self.ops.push(Op::Dabs(a, b)),
                    }
                    continue;
                }
            }
            if s.brush == Brush::Fill && s.color == 0 {
                // An invisible outline; a picture's corners if it places one.
                if let Some(&(id, opacity, crop)) = objs.image_of.get(&i.stroke) {
                    let p = scene.stroke_points(i.stroke);
                    if p.len() == 4 {
                        let mut corners = [0.0; 8];
                        for (k, q) in p.iter().enumerate() {
                            corners[2 * k] = i.ox + q[0] * i.scale;
                            corners[2 * k + 1] = i.oy + q[1] * i.scale;
                        }
                        let misc = [self.vw, self.vh, opacity as f32 / 255.0, 0.0];
                        let a = objs
                            .image_adj
                            .get(&i.stroke)
                            .copied()
                            .unwrap_or(crate::objects::NO_ADJUST);
                        // Highlighter from before the picture stays under it.
                        self.flush();
                        self.flush_hl();
                        self.ops.push(Op::Pic(self.pics.len()));
                        self.pics.push((
                            id,
                            ImgInst {
                                corners,
                                misc,
                                crop,
                                adj: [a[0], a[1], a[2], 0.0],
                            },
                        ));
                    }
                }
                continue;
            }
            let len = if s.brush == Brush::Fill {
                1 // one instance covers the whole polygon
            } else {
                s.len as usize
            };
            if s.brush == Brush::Highlighter {
                push_windows(&mut self.hl, i.stroke, len, i.ox, i.oy, i.scale);
            } else {
                push_windows(&mut self.ink, i.stroke, len, i.ox, i.oy, i.scale);
            }
        }
        self.flush();
        self.flush_hl();
        if li == 0 {
            self.segment(None);
        }
    }
}

impl Renderer {
    /// Upload a picture with its mip chain.
    fn picture(&self, a: &crate::images::Asset) -> Option<wgpu::BindGroup> {
        let levels = crate::images::mips(a, self.device.limits().max_texture_dimension_2d)?;
        let (w, h) = levels[0].dimensions();
        let tex = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("picture"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: levels.len() as u32,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        for (m, img) in levels.iter().enumerate() {
            let (lw, lh) = img.dimensions();
            self.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &tex,
                    mip_level: m as u32,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                img.as_raw(),
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(4 * lw),
                    rows_per_image: Some(lh),
                },
                wgpu::Extent3d {
                    width: lw,
                    height: lh,
                    depth_or_array_layers: 1,
                },
            );
        }
        let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
        Some(self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("picture"),
            layout: &self.img_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        }))
    }
}

fn push_windows(list: &mut Vec<InstGpu>, stroke: u32, len: usize, ox: f32, oy: f32, scale: f32) {
    let windows = len.saturating_sub(1).div_ceil(MAX_SEG).max(1);
    for k in 0..windows {
        list.push(InstGpu {
            stroke,
            first: (k * MAX_SEG) as u32,
            ox,
            oy,
            scale,
            _pad: 0,
        });
    }
}

fn to_rec(s: &ogpaper_core::Stroke) -> StrokeRec {
    rec(s.start, s.len, s.brush, s.dash, s.width, s.color)
}

fn upload_scene(device: &wgpu::Device, queue: &wgpu::Queue, scene: &Scene) -> (DataTex, DataTex) {
    let strokes = DataTex::new(
        device,
        "strokes",
        wgpu::TextureFormat::Rgba32Uint,
        16,
        scene.strokes.len() + HEADROOM_STROKES + 1,
    );
    let points = DataTex::new(
        device,
        "points",
        wgpu::TextureFormat::Rgba32Float,
        16,
        scene.points.len() + HEADROOM_POINTS + WET_PTS,
    );
    let recs: Vec<StrokeRec> = scene.strokes.iter().map(to_rec).collect();
    strokes.write(queue, 0, bytemuck::cast_slice(&recs));
    points.write(queue, 0, bytemuck::cast_slice(&scene.points));
    (strokes, points)
}

fn make_bind(
    device: &wgpu::Device,
    bgl: &wgpu::BindGroupLayout,
    globals: &wgpu::Buffer,
    strokes: &DataTex,
    points: &DataTex,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("canvas"),
        layout: bgl,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: globals.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(&strokes.view),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::TextureView(&points.view),
            },
        ],
    })
}

#[cfg(test)]
mod tests {
    /// Derivatives (fwidth, dpdx, dpdy) only at a function's top level:
    /// WebGPU (Chrome's Tint) rejects them in branches on per-pixel values,
    /// which naga's validator lets through, and every frame then draws black.
    #[test]
    fn derivatives_stay_in_uniform_control_flow() {
        for (name, src) in [
            ("shader.wgsl", include_str!("shader.wgsl")),
            ("dab.wgsl", include_str!("dab.wgsl")),
            ("grid.wgsl", include_str!("grid.wgsl")),
            ("image.wgsl", include_str!("image.wgsl")),
        ] {
            for (i, line) in src.lines().enumerate() {
                let code = line.split("//").next().unwrap_or("");
                if ["fwidth(", "dpdx(", "dpdy("]
                    .iter()
                    .any(|d| code.contains(d))
                {
                    let indent = line.len() - line.trim_start().len();
                    assert!(indent <= 4, "{name}:{}: derivative inside a block", i + 1);
                }
            }
        }
    }

    /// The canvas shader parses and validates (wgpu would only find out at
    /// pipeline creation, on the user's machine).
    #[test]
    fn shader_validates() {
        use wgpu::naga;
        for src in [
            include_str!("shader.wgsl"),
            include_str!("image.wgsl"),
            include_str!("dab.wgsl"),
            include_str!("grid.wgsl"),
        ] {
            let module = naga::front::wgsl::parse_str(src)
                .unwrap_or_else(|e| panic!("{}", e.emit_to_string(src)));
            naga::valid::Validator::new(
                naga::valid::ValidationFlags::all(),
                naga::valid::Capabilities::empty(),
            )
            .validate(&module)
            .unwrap_or_else(|e| panic!("{e:?}"));
        }
    }
}
