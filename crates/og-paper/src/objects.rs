// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// Copyright (c) 2026 OmegaGiven and contributors

//! Editable objects. A freehand stroke is its own object; a shape or a text
//! is a *group*: the settings it was made from plus the strokes generated
//! from them. Editing (move, resize, rotate, restyle, reorder) never changes
//! strokes in place: it deletes them and adds new ones in one undoable step,
//! so undo, the timeline, autosave and sync all keep working unchanged.

use std::collections::HashMap;

use ogpaper_core::{Brush, Camera, CellAddr, Dash, Scene, Style};

use crate::font::{self, Align, FontId, Mark};
use crate::images::Asset;
use crate::shapes::{self, Geom, Piece, ShapeStyle};

/// How text looks.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct TextStyle {
    /// A font in the registry (stored by name in files).
    pub font: FontId,
    pub align: Align,
    pub color: u32,
    /// 0..=255.
    pub opacity: u8,
    /// Extra room after each letter (cap heights) and line height (times
    /// the font's own).
    pub letter: f32,
    pub line: f32,
}

impl Default for TextStyle {
    fn default() -> Self {
        Self {
            font: font::default_font(),
            align: Align::Left,
            color: shapes::rgba(28, 28, 36, 255),
            opacity: 255,
            letter: 0.0,
            line: 1.0,
        }
    }
}

impl TextStyle {
    pub fn spacing(&self) -> font::Spacing {
        font::Spacing {
            letter: self.letter as f64,
            line: self.line as f64,
        }
    }

    /// Letter and line spacing as the font has them.
    pub fn plain_spacing(&self) -> bool {
        self.letter == 0.0 && self.line == 1.0
    }
}

#[derive(Clone, PartialEq, Debug)]
pub enum ObjData {
    /// `width` is the outline width in frame units.
    Shape {
        style: ShapeStyle,
        geom: Geom,
        width: f64,
        seed: u32,
    },
    /// `geom.center` is the text box's centre, `geom.half` its half size,
    /// `size` the cap height (frame units).
    Text {
        text: String,
        style: TextStyle,
        geom: Geom,
        size: f64,
        seed: u32,
    },
    /// A text box (Text › Text box): `geom` is the box; the words wrap to
    /// stay inside it and get smaller to fit (`size` is the cap height they
    /// start from). `border` is its outline and fill, when it has one.
    /// Older apps read it as a text (see `textbox_as_text`).
    TextBox {
        text: String,
        style: TextStyle,
        geom: Geom,
        size: f64,
        border: Option<(ShapeStyle, f64)>,
        seed: u32,
    },
    /// A picture: `geom` is its box; its file is in [`Objects::images`].
    /// `crop` is the part shown: left, top, right, bottom as fractions of
    /// the picture ([0, 0, 1, 1] is all of it).
    Image {
        id: u64,
        geom: Geom,
        opacity: u8,
        crop: [f32; 4],
        /// Brightness (-1..1, added), contrast and saturation (times; 1 as
        /// it is): see `NO_ADJUST`.
        adjust: [f32; 3],
    },
    /// Rows of cells drawn as a grid; `size` is the cap height and `geom`
    /// the whole table's box.
    Table {
        cells: Vec<Vec<String>>,
        style: TextStyle,
        geom: Geom,
        size: f64,
        seed: u32,
    },
    /// An audio clip: a small player; its sound is in [`Objects::images`]
    /// (the store pictures use, by content hash), `dur_ms` long. Older apps
    /// read it as a rounded box (see `audio_as_shape` and `snapshot`).
    Audio {
        id: u64,
        geom: Geom,
        dur_ms: u32,
        seed: u32,
    },
    /// A window onto another view of the canvas: an outline (a shape's, or
    /// freehand when `geom.pts` holds a loop) and what shows inside it.
    Portal {
        style: ShapeStyle,
        geom: Geom,
        width: f64,
        seed: u32,
        view: PortalView,
    },
    /// A group of things picked and changed as one (Group in the selection
    /// panel). It draws nothing of its own: its strokes are its members'
    /// (each keeps its own object), and `geom` is the box around them.
    /// Older apps read it as an invisible box (see `bundle_as_shape`).
    Bundle { geom: Geom, comp: Option<Comp> },
    /// A frame (artboard, Shapes › Frame): a named white page on the
    /// canvas, listed in Settings › Frames to fly to and export. Older apps read
    /// it as a white box (see `frame_as_shape`).
    Frame { geom: Geom, name: String },
    /// A layer's name and look (`layers::LayerFx`), kept on the layer
    /// itself (its draw order is in the layer's band), so they save, sync,
    /// undo and move with it. It draws nothing and can't be picked.
    LayerLook {
        geom: Geom,
        name: String,
        fx: crate::layers::LayerFx,
    },
}

/// A group made a component (see `components`): its main, or a copy that
/// is remade from the main whenever the main changes.
#[derive(Clone, Debug, PartialEq)]
pub struct Comp {
    /// The same for the main and all its copies.
    pub id: u64,
    pub main: bool,
    pub name: String,
    /// A copy's size, times the main's (across, down).
    pub k: [f64; 2],
}

/// What a portal shows: a saved view, as a bookmark keeps it.
#[derive(Clone, Debug)]
pub struct PortalView {
    /// The view's name (the bookmark it came from), for the panel.
    pub name: String,
    pub cam: Camera,
    /// Smaller side of the screen (px) the view was saved on: that much of
    /// it fills the portal's smaller side.
    pub view_px: f64,
}

impl PartialEq for PortalView {
    fn eq(&self, o: &Self) -> bool {
        self.name == o.name
            && self.cam.cell == o.cam.cell
            && self.cam.off == o.cam.off
            && self.cam.scale == o.cam.scale
            && self.view_px == o.view_px
    }
}

/// A portal's window background (the paper).
pub const PORTAL_PAPER: u32 = u32::from_le_bytes([245, 242, 235, 255]);

/// A picture's crop when all of it shows.
pub const FULL_CROP: [f32; 4] = [0.0, 0.0, 1.0, 1.0];
/// A picture as it is: no brightness, contrast or saturation change.
pub const NO_ADJUST: [f32; 3] = [0.0, 1.0, 1.0];

/// A shape or a text: its settings, in the units of `cell`, and its strokes.
#[derive(Clone, Debug)]
pub struct Group {
    pub cell: CellAddr,
    pub data: ObjData,
    pub strokes: Vec<u32>,
}

/// Something that can be selected.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum ObjRef {
    Ink(u32),
    Group(u32),
}

#[derive(Default)]
pub struct Objects {
    pub groups: Vec<Group>,
    pub of_stroke: HashMap<u32, u32>,
    /// Picture files by id.
    pub images: HashMap<u64, Asset>,
    /// The stroke that places a picture (its corners): picture id, opacity
    /// and crop.
    pub image_of: HashMap<u32, (u64, u8, [f32; 4])>,
    /// Pictures with their colors adjusted (by the stroke placing them).
    pub image_adj: HashMap<u32, [f32; 3]>,
    /// A portal's window (its first stroke, a fill): the portal's group.
    pub portal_of: HashMap<u32, u32>,
    /// Layers' looks (`ObjData::LayerLook`): their groups, and strokes.
    pub looks: Vec<u32>,
    pub look_strokes: std::collections::HashSet<u32>,
    /// A stroke in a group (`ObjData::Bundle`): that group. Its own
    /// object (the shape, text… or ink it is) stays in `of_stroke`.
    pub bundle_of: HashMap<u32, u32>,
}

impl Objects {
    /// What picking `stroke` picks: its group, if it is in one, else its
    /// own object.
    pub fn obj_of(&self, stroke: u32) -> ObjRef {
        match self.bundle_of.get(&stroke) {
            Some(&b) => ObjRef::Group(b),
            None => self.own_obj(stroke),
        }
    }

    /// The object `stroke` is part of, groups aside.
    pub fn own_obj(&self, stroke: u32) -> ObjRef {
        match self.of_stroke.get(&stroke) {
            Some(&g) => ObjRef::Group(g),
            None => ObjRef::Ink(stroke),
        }
    }

    pub fn strokes<'a>(&'a self, r: &'a ObjRef) -> &'a [u32] {
        match r {
            ObjRef::Ink(id) => std::slice::from_ref(id),
            ObjRef::Group(g) => &self.groups[*g as usize].strokes,
        }
    }

    pub fn add(&mut self, g: Group) -> u32 {
        let gi = self.groups.len() as u32;
        if matches!(g.data, ObjData::Bundle { .. }) {
            for &s in &g.strokes {
                self.bundle_of.insert(s, gi);
            }
            self.groups.push(g);
            return gi;
        }
        for &s in &g.strokes {
            self.of_stroke.insert(s, gi);
        }
        if let ObjData::Image {
            id,
            opacity,
            crop,
            adjust,
            ..
        } = g.data
        {
            for &s in &g.strokes {
                self.image_of.insert(s, (id, opacity, crop));
                if adjust != NO_ADJUST {
                    self.image_adj.insert(s, adjust);
                }
            }
        }
        if matches!(g.data, ObjData::LayerLook { .. }) {
            self.looks.push(gi);
            self.look_strokes.extend(g.strokes.iter().copied());
        }
        if let (ObjData::Portal { .. }, Some(&s)) = (&g.data, g.strokes.first()) {
            self.portal_of.insert(s, gi);
        }
        self.groups.push(g);
        gi
    }

    /// Whether `r` is a group (`ObjData::Bundle`).
    pub fn is_bundle(&self, r: &ObjRef) -> bool {
        matches!(r, ObjRef::Group(g)
            if matches!(self.groups.get(*g as usize).map(|x| &x.data), Some(ObjData::Bundle { .. })))
    }

    /// A group's members (each thing in it), bottom to top as stored.
    pub fn members(&self, g: u32) -> Vec<ObjRef> {
        let mut seen = std::collections::HashSet::new();
        self.groups[g as usize]
            .strokes
            .iter()
            .map(|&s| self.own_obj(s))
            .filter(|r| seen.insert(*r))
            .collect()
    }

    /// Rebuild the stroke maps from the groups (after groups' data
    /// changed kind on loading: see `snapshot`).
    pub fn reindex(&mut self) {
        let groups = std::mem::take(&mut self.groups);
        self.of_stroke.clear();
        self.bundle_of.clear();
        self.image_of.clear();
        self.image_adj.clear();
        self.looks.clear();
        self.look_strokes.clear();
        self.portal_of.clear();
        for g in groups {
            self.add(g);
        }
    }

    pub fn alive(&self, scene: &Scene, r: &ObjRef) -> bool {
        // Any stroke left: the eraser can take marks out of a group and
        // leave its picture.
        self.strokes(r)
            .iter()
            .any(|&s| !scene.strokes[s as usize].deleted)
    }
}

/// Origin and side of `cell` in camera-cell units.
pub fn frame(cell: &CellAddr, cam: &Camera) -> ([f64; 2], f64) {
    (cell.origin_in(&cam.cell), cell.side_in(&cam.cell))
}

/// An edit to apply to points in camera-cell units.
#[derive(Clone, Copy, Debug)]
pub enum Op {
    Move([f64; 2]),
    /// Scale by (sx, sy) about `pivot`, along axes turned by `rot`.
    Scale {
        pivot: [f64; 2],
        sx: f64,
        sy: f64,
        rot: f64,
    },
    Rotate {
        pivot: [f64; 2],
        angle: f64,
    },
    /// Move `from` to `to`, scaling by `k` across and down about it (a
    /// component's copy made from its main).
    Fit {
        from: [f64; 2],
        to: [f64; 2],
        k: [f64; 2],
    },
}

impl Op {
    pub fn apply(&self, p: [f64; 2]) -> [f64; 2] {
        match *self {
            Op::Move(d) => [p[0] + d[0], p[1] + d[1]],
            Op::Scale { pivot, sx, sy, rot } => {
                let (s, c) = rot.sin_cos();
                let d = [p[0] - pivot[0], p[1] - pivot[1]];
                // Into the box's axes, scale, and back.
                let (u, v) = (d[0] * c + d[1] * s, -d[0] * s + d[1] * c);
                let (u, v) = (u * sx, v * sy);
                [pivot[0] + u * c - v * s, pivot[1] + u * s + v * c]
            }
            Op::Rotate { pivot, angle } => {
                let (s, c) = angle.sin_cos();
                let d = [p[0] - pivot[0], p[1] - pivot[1]];
                [
                    pivot[0] + d[0] * c - d[1] * s,
                    pivot[1] + d[0] * s + d[1] * c,
                ]
            }
            Op::Fit { from, to, k } => [
                to[0] + (p[0] - from[0]) * k[0],
                to[1] + (p[1] - from[1]) * k[1],
            ],
        }
    }

    /// How much lengths grow (for stroke widths and text size).
    pub fn scale_factor(&self) -> f64 {
        match *self {
            Op::Scale { sx, sy, .. } => (sx * sy).abs().sqrt(),
            Op::Fit { k, .. } => (k[0] * k[1]).abs().sqrt(),
            _ => 1.0,
        }
    }

    /// Apply to a point given in a cell's local units (origin `o`, side `side`
    /// in camera units).
    pub fn apply_local(&self, p: [f64; 2], o: [f64; 2], side: f64) -> [f64; 2] {
        let q = self.apply([o[0] + p[0] * side, o[1] + p[1] * side]);
        [(q[0] - o[0]) / side, (q[1] - o[1]) / side]
    }

    /// The geometry after the edit (camera units in, camera units out).
    fn geom(&self, g: &Geom) -> Geom {
        let mut out = g.clone();
        out.center = self.apply(g.center);
        out.pts = g.pts.iter().map(|&p| self.apply(p)).collect();
        let me = match *self {
            // As a scale along the page's axes (the move is in `apply`).
            Op::Fit { k, from, .. } => Op::Scale {
                pivot: from,
                sx: k[0],
                sy: k[1],
                rot: 0.0,
            },
            op => op,
        };
        match me {
            Op::Move(_) | Op::Fit { .. } => {}
            Op::Rotate { angle, .. } => out.rot += angle,
            Op::Scale { sx, sy, rot, .. } => {
                // Box shapes keep their own axes: scale along them when they
                // line up with the selection's, else uniformly.
                let d = (g.rot - rot).rem_euclid(std::f64::consts::FRAC_PI_2);
                let aligned = d < 1e-6 || (std::f64::consts::FRAC_PI_2 - d) < 1e-6;
                if aligned {
                    let quarter = ((g.rot - rot) / std::f64::consts::FRAC_PI_2).round() as i64;
                    let (ax, ay) = if quarter.rem_euclid(2) == 0 {
                        (sx, sy)
                    } else {
                        (sy, sx)
                    };
                    out.half = [g.half[0] * ax, g.half[1] * ay];
                } else {
                    let k = (sx * sy).abs().sqrt();
                    out.half = [g.half[0] * k, g.half[1] * k];
                }
            }
        }
        out
    }
}

fn geom_map(g: &Geom, f: impl Fn([f64; 2]) -> [f64; 2], k: f64) -> Geom {
    Geom {
        center: f(g.center),
        half: [g.half[0] * k, g.half[1] * k],
        rot: g.rot,
        pts: g.pts.iter().map(|&p| f(p)).collect(),
    }
}

impl ObjData {
    /// The file it shows or plays, kept with the pictures (by id).
    pub fn blob_id(&self) -> Option<u64> {
        match self {
            ObjData::Image { id, .. } | ObjData::Audio { id, .. } => Some(*id),
            _ => None,
        }
    }

    pub fn geom(&self) -> &Geom {
        match self {
            ObjData::Shape { geom, .. }
            | ObjData::Text { geom, .. }
            | ObjData::TextBox { geom, .. }
            | ObjData::Image { geom, .. }
            | ObjData::Table { geom, .. }
            | ObjData::Audio { geom, .. }
            | ObjData::Portal { geom, .. }
            | ObjData::Bundle { geom, .. }
            | ObjData::Frame { geom, .. }
            | ObjData::LayerLook { geom, .. } => geom,
        }
    }

    /// Convert lengths and positions between frames: `f` maps points, `k`
    /// scales lengths.
    pub fn map(&self, f: impl Fn([f64; 2]) -> [f64; 2], k: f64) -> ObjData {
        match self {
            ObjData::TextBox {
                text,
                style,
                geom,
                size,
                border,
                seed,
            } => ObjData::TextBox {
                text: text.clone(),
                style: *style,
                geom: geom_map(geom, &f, k),
                size: size * k,
                border: border.map(|(s, w)| (s, w * k)),
                seed: *seed,
            },
            ObjData::Bundle { geom, comp } => ObjData::Bundle {
                geom: geom_map(geom, &f, k),
                comp: comp.clone(),
            },
            ObjData::Frame { geom, name } => ObjData::Frame {
                geom: geom_map(geom, &f, k),
                name: name.clone(),
            },
            ObjData::LayerLook { geom, name, fx } => ObjData::LayerLook {
                geom: geom_map(geom, &f, k),
                name: name.clone(),
                fx: *fx,
            },
            ObjData::Shape {
                style,
                geom,
                width,
                seed,
            } => ObjData::Shape {
                style: *style,
                geom: geom_map(geom, &f, k),
                width: width * k,
                seed: *seed,
            },
            ObjData::Text {
                text,
                style,
                geom,
                size,
                seed,
            } => ObjData::Text {
                text: text.clone(),
                style: *style,
                geom: geom_map(geom, &f, k),
                size: size * k,
                seed: *seed,
            },
            ObjData::Image {
                id,
                geom,
                opacity,
                crop,
                adjust,
            } => ObjData::Image {
                id: *id,
                geom: geom_map(geom, &f, k),
                opacity: *opacity,
                crop: *crop,
                adjust: *adjust,
            },
            ObjData::Table {
                cells,
                style,
                geom,
                size,
                seed,
            } => ObjData::Table {
                cells: cells.clone(),
                style: *style,
                geom: geom_map(geom, &f, k),
                size: size * k,
                seed: *seed,
            },
            ObjData::Audio {
                id,
                geom,
                dur_ms,
                seed,
            } => ObjData::Audio {
                id: *id,
                geom: geom_map(geom, &f, k),
                dur_ms: *dur_ms,
                seed: *seed,
            },
            ObjData::Portal {
                style,
                geom,
                width,
                seed,
                view,
            } => ObjData::Portal {
                style: *style,
                geom: geom_map(geom, &f, k),
                width: width * k,
                seed: *seed,
                view: view.clone(),
            },
        }
    }

    /// The edit applied (camera units).
    pub fn edited(&self, op: &Op) -> ObjData {
        match self {
            // Resized, the box changes and the words fit it again.
            ObjData::TextBox {
                text,
                style,
                geom,
                size,
                border,
                seed,
            } => ObjData::TextBox {
                text: text.clone(),
                style: *style,
                geom: op.geom(geom),
                size: *size,
                border: *border,
                seed: *seed,
            },
            ObjData::Bundle { geom, comp } => ObjData::Bundle {
                geom: op.geom(geom),
                comp: comp.clone(),
            },
            ObjData::Frame { geom, name } => ObjData::Frame {
                geom: op.geom(geom),
                name: name.clone(),
            },
            d @ ObjData::LayerLook { .. } => d.clone(),
            ObjData::Shape {
                style,
                geom,
                width,
                seed,
            } => ObjData::Shape {
                style: *style,
                geom: op.geom(geom),
                width: *width,
                seed: *seed,
            },
            ObjData::Text {
                text,
                style,
                geom,
                size,
                seed,
            } => {
                let k = op.scale_factor();
                let mut g = op.geom(geom);
                g.half = [geom.half[0] * k, geom.half[1] * k];
                ObjData::Text {
                    text: text.clone(),
                    style: *style,
                    geom: g,
                    size: size * k,
                    seed: *seed,
                }
            }
            ObjData::Image {
                id,
                geom,
                opacity,
                crop,
                adjust,
            } => ObjData::Image {
                id: *id,
                geom: op.geom(geom),
                opacity: *opacity,
                crop: *crop,
                adjust: *adjust,
            },
            ObjData::Table {
                cells,
                style,
                geom,
                size,
                seed,
            } => {
                let k = op.scale_factor();
                let mut g = op.geom(geom);
                g.half = [geom.half[0] * k, geom.half[1] * k];
                ObjData::Table {
                    cells: cells.clone(),
                    style: *style,
                    geom: g,
                    size: size * k,
                    seed: *seed,
                }
            }
            ObjData::Audio {
                id,
                geom,
                dur_ms,
                seed,
            } => ObjData::Audio {
                id: *id,
                geom: op.geom(geom),
                dur_ms: *dur_ms,
                seed: *seed,
            },
            ObjData::Portal {
                style,
                geom,
                width,
                seed,
                view,
            } => ObjData::Portal {
                style: *style,
                geom: op.geom(geom),
                width: *width,
                seed: *seed,
                view: view.clone(),
            },
        }
    }

    /// The strokes to store, in frame units.
    pub fn pieces(&self) -> Vec<Piece> {
        match self {
            ObjData::Bundle { .. } => vec![],
            // An unseen dot: a fill with no color and no area.
            ObjData::LayerLook { geom, .. } => vec![Piece {
                pts: vec![geom.center; 3],
                width: 0.0,
                brush: ogpaper_core::Brush::Fill,
                dash: ogpaper_core::Dash::Solid,
                color: 0,
                bridges: vec![],
            }],
            d @ ObjData::Frame { .. } => d.frame_as_shape().map(|s| s.pieces()).unwrap_or_default(),
            ObjData::Shape {
                style,
                geom,
                width,
                seed,
            } => shapes::pieces(style, geom, *width, *seed),
            ObjData::Text {
                text,
                style,
                geom,
                size,
                seed,
            } => text_pieces(text, style, geom, *size, *seed),
            ObjData::TextBox {
                text,
                style,
                geom,
                size,
                border,
                seed,
            } => textbox_pieces(text, style, geom, *size, border.as_ref(), *seed),
            // One invisible polygon on the picture's corners: it places the
            // picture (the renderer draws it there) and makes it selectable.
            ObjData::Image { .. } => vec![Piece {
                pts: self.extent(),
                width: 0.0,
                brush: Brush::Fill,
                dash: Dash::Solid,
                color: 0,
                bridges: vec![],
            }],
            ObjData::Table {
                cells,
                style,
                geom,
                size,
                seed,
            } => table_pieces(cells, style, geom, *size, *seed),
            ObjData::Portal {
                style,
                geom,
                width,
                seed,
                ..
            } => portal_pieces(style, geom, *width, *seed),
            ObjData::Audio { geom, seed, .. } => audio_pieces(geom, *seed),
        }
    }

    /// A text box as the text older apps read: its words as wrapped, at
    /// the size that fits (see `snapshot`).
    pub fn textbox_as_text(&self) -> Option<ObjData> {
        let ObjData::TextBox {
            text,
            style,
            geom,
            size,
            border,
            seed,
        } = self
        else {
            return None;
        };
        let pad = textbox_pad(geom, *size, border.is_some());
        let (lines, fit) = textbox_fit(
            text,
            style,
            geom.half[0].abs() * 2.0 - 2.0 * pad,
            geom.half[1].abs() * 2.0 - 2.0 * pad,
            *size,
        );
        Some(ObjData::Text {
            text: lines,
            style: *style,
            geom: geom.clone(),
            size: fit,
            seed: *seed,
        })
    }

    /// A text made a text box with the words `text`, starting at cap
    /// height `size` (see `textbox_as_text`).
    pub fn into_textbox(self, text: String, size: f64, border: Option<(ShapeStyle, f64)>) -> ObjData {
        match self {
            ObjData::Text {
                style, geom, seed, ..
            }
            | ObjData::TextBox {
                style, geom, seed, ..
            } => ObjData::TextBox {
                text,
                style,
                geom,
                size,
                border,
                seed,
            },
            other => other,
        }
    }

    /// A portal as a plain shape: a window filled with paper. Older apps
    /// read portals as this (see `snapshot`).
    pub fn portal_as_shape(&self) -> Option<ObjData> {
        let ObjData::Portal {
            style,
            geom,
            width,
            seed,
            ..
        } = self
        else {
            return None;
        };
        Some(ObjData::Shape {
            style: ShapeStyle {
                fill: PORTAL_PAPER,
                fill_style: shapes::FillStyle::Solid,
                ..*style
            },
            geom: geom.clone(),
            width: *width,
            seed: *seed,
        })
    }

    /// An audio clip as a plain shape: the player's rounded box. Older apps
    /// read clips as this (see `snapshot`).
    pub fn audio_as_shape(&self) -> Option<ObjData> {
        let ObjData::Audio { geom, seed, .. } = self else {
            return None;
        };
        Some(ObjData::Shape {
            style: audio_box_style(),
            geom: geom.clone(),
            width: geom.half[1] * 0.08,
            seed: *seed,
        })
    }

    /// A group as a plain shape older apps can read: an invisible box.
    pub fn bundle_as_shape(&self) -> Option<ObjData> {
        let ObjData::Bundle { geom, .. } = self else {
            return None;
        };
        Some(ObjData::Shape {
            style: ShapeStyle {
                opacity: 0,
                ..ShapeStyle::default()
            },
            geom: geom.clone(),
            width: 0.0,
            seed: 0,
        })
    }

    /// A layer's look as a plain shape: invisible.
    pub fn look_as_shape(&self) -> Option<ObjData> {
        let ObjData::LayerLook { geom, .. } = self else {
            return None;
        };
        Some(ObjData::Shape {
            style: ShapeStyle {
                opacity: 0,
                ..ShapeStyle::default()
            },
            geom: geom.clone(),
            width: 0.0,
            seed: 0,
        })
    }

    /// A shape made a layer's look (see `look_as_shape`).
    pub fn into_look(self, name: String, fx: crate::layers::LayerFx) -> ObjData {
        match self {
            ObjData::Shape { geom, .. } | ObjData::LayerLook { geom, .. } => {
                ObjData::LayerLook { geom, name, fx }
            }
            other => other,
        }
    }

    /// A frame as a plain shape: a white page with a light edge.
    pub fn frame_as_shape(&self) -> Option<ObjData> {
        let ObjData::Frame { geom, .. } = self else {
            return None;
        };
        Some(ObjData::Shape {
            style: ShapeStyle {
                kind: shapes::ShapeKind::Rect,
                stroke: shapes::rgba(200, 200, 206, 255),
                fill: shapes::rgba(255, 255, 255, 255),
                fill_style: shapes::FillStyle::Solid,
                sloppiness: shapes::Sloppiness::Architect,
                round: false,
                ..ShapeStyle::default()
            },
            geom: geom.clone(),
            width: geom.half[0].min(geom.half[1]).abs() * 0.004,
            seed: 0,
        })
    }

    /// A shape made a frame named `name` (see `frame_as_shape`).
    pub fn into_frame(self, name: String) -> ObjData {
        match self {
            ObjData::Shape { geom, .. } | ObjData::Frame { geom, .. } => {
                ObjData::Frame { geom, name }
            }
            other => other,
        }
    }

    /// A shape made a group (see `bundle_as_shape`).
    pub fn into_bundle(self) -> ObjData {
        match self {
            ObjData::Shape { geom, .. } => ObjData::Bundle { geom, comp: None },
            other => other,
        }
    }

    /// A shape made an audio clip (see `audio_as_shape`).
    pub fn into_audio(self, id: u64, dur_ms: u32) -> ObjData {
        match self {
            ObjData::Shape { geom, seed, .. } | ObjData::Audio { geom, seed, .. } => {
                ObjData::Audio {
                    id,
                    geom,
                    dur_ms,
                    seed,
                }
            }
            other => other,
        }
    }

    /// A shape made a portal onto `view` (see `portal_as_shape`).
    pub fn into_portal(self, view: PortalView) -> ObjData {
        match self {
            ObjData::Shape {
                style,
                geom,
                width,
                seed,
            } => ObjData::Portal {
                style: ShapeStyle {
                    fill_style: shapes::FillStyle::None,
                    ..style
                },
                geom,
                width,
                seed,
                view,
            },
            ObjData::Portal {
                style,
                geom,
                width,
                seed,
                ..
            } => ObjData::Portal {
                style,
                geom,
                width,
                seed,
                view,
            },
            d => d,
        }
    }

    /// The points that bound it (frame units), for choosing its cell.
    pub fn extent(&self) -> Vec<[f64; 2]> {
        let g = self.geom();
        if !g.pts.is_empty() {
            return g.pts.clone();
        }
        let (s, c) = g.rot.sin_cos();
        [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]]
            .iter()
            .map(|u| {
                let (x, y) = (u[0] * g.half[0], u[1] * g.half[1]);
                [g.center[0] + x * c - y * s, g.center[1] + x * s + y * c]
            })
            .collect()
    }
}

/// A portal's loop: its freehand points, or its shape's outline.
pub fn portal_outline(style: &ShapeStyle, geom: &Geom) -> Vec<[f64; 2]> {
    if geom.pts.len() >= 3 {
        geom.pts.clone()
    } else {
        let mut st = *style;
        if st.kind.is_linear() {
            st.kind = shapes::ShapeKind::Rect;
        }
        shapes::outline(&st, geom)
    }
}

/// A portal's strokes: first the window (a fill the renderer draws the
/// view into), then the outline.
/// The audio player's box: rounded, light, with a dark outline.
fn audio_box_style() -> ShapeStyle {
    ShapeStyle {
        kind: shapes::ShapeKind::Rect,
        stroke: u32::from_le_bytes([60, 64, 84, 255]),
        fill: u32::from_le_bytes([236, 240, 252, 255]),
        fill_style: shapes::FillStyle::Solid,
        sloppiness: shapes::Sloppiness::Architect,
        round: true,
        ..ShapeStyle::default()
    }
}

/// Where the play button and the wave go in an audio player (box-local,
/// before rotation): the play circle's centre and radius, and the wave's
/// left and right ends.
pub fn audio_layout(geom: &Geom) -> ([f64; 2], f64, f64, f64) {
    let [hw, hh] = geom.half;
    let r = hh * 0.62;
    let play = [-hw + hh, 0.0];
    (play, r, -hw + 2.0 * hh, hw - hh * 0.5)
}

/// An audio player: its box, a play triangle and a row of wave bars.
fn audio_pieces(geom: &Geom, seed: u32) -> Vec<Piece> {
    let mut out = shapes::pieces(&audio_box_style(), geom, geom.half[1] * 0.08, seed);
    let place = |p: [f64; 2]| {
        let (s, c) = geom.rot.sin_cos();
        [
            geom.center[0] + p[0] * c - p[1] * s,
            geom.center[1] + p[0] * s + p[1] * c,
        ]
    };
    let ink = u32::from_le_bytes([60, 64, 84, 255]);
    let (play, r, w0, w1) = audio_layout(geom);
    // The play button: a disc with a triangle.
    let disc: Vec<[f64; 2]> = (0..24)
        .map(|i| {
            let a = i as f64 / 24.0 * std::f64::consts::TAU;
            place([play[0] + r * a.cos(), play[1] + r * a.sin()])
        })
        .collect();
    out.push(Piece {
        pts: disc,
        width: 0.0,
        brush: Brush::Fill,
        dash: Dash::Solid,
        color: u32::from_le_bytes([200, 40, 90, 255]),
        bridges: vec![],
    });
    let t = r * 0.5;
    out.push(Piece {
        pts: vec![
            place([play[0] - t * 0.6, play[1] - t]),
            place([play[0] + t, play[1]]),
            place([play[0] - t * 0.6, play[1] + t]),
        ],
        width: 0.0,
        brush: Brush::Fill,
        dash: Dash::Solid,
        color: u32::from_le_bytes([255, 255, 255, 255]),
        bridges: vec![],
    });
    // The wave: bars of a steady made-up height pattern (from the seed).
    let n = 14;
    let step = (w1 - w0) / n as f64;
    for i in 0..n {
        let h = (seed
            .wrapping_mul(2_654_435_761)
            .wrapping_add(i as u32 * 40_503)
            >> 8)
            % 100;
        let h = geom.half[1] * (0.18 + 0.5 * h as f64 / 100.0);
        let x = w0 + step * (i as f64 + 0.5);
        out.push(Piece {
            pts: vec![place([x, -h]), place([x, h])],
            width: (step * 0.45).max(geom.half[1] * 0.04),
            brush: Brush::Marker,
            dash: Dash::Solid,
            color: ink,
            bridges: vec![],
        });
    }
    out
}

fn portal_pieces(style: &ShapeStyle, geom: &Geom, width: f64, seed: u32) -> Vec<Piece> {
    let poly = portal_outline(style, geom);
    if poly.len() < 3 {
        return vec![];
    }
    let mut out = vec![Piece {
        pts: poly.clone(),
        width: 0.0,
        brush: Brush::Fill,
        dash: Dash::Solid,
        color: PORTAL_PAPER,
        bridges: vec![],
    }];
    let [r, g, b, a] = style.stroke.to_le_bytes();
    let stroke = u32::from_le_bytes([r, g, b, ((a as u32 * style.opacity as u32) / 255) as u8]);
    if width <= 0.0 || stroke.to_le_bytes()[3] == 0 {
        // No outline: just the window.
        return out;
    }
    if geom.pts.len() >= 3 {
        let mut ring = poly;
        ring.push(ring[0]);
        out.push(Piece {
            pts: ring,
            width,
            brush: Brush::Marker,
            dash: style.dash,
            color: stroke,
            bridges: vec![],
        });
    } else {
        let mut st = *style;
        st.fill_style = shapes::FillStyle::None;
        if st.kind.is_linear() {
            st.kind = shapes::ShapeKind::Rect;
        }
        out.extend(shapes::pieces(&st, geom, width, seed));
    }
    out
}

/// Text box size (frame units) for `text` at cap height `size`.
pub fn text_box(text: &str, style: &TextStyle, size: f64) -> [f64; 2] {
    let (_, b) = font::layout_spaced(text, style.font, style.align, 0, style.spacing());
    let u = size / 6.0;
    [b[0] * u, b[1] * u]
}

/// Column widths, row heights and padding of a table (frame units).
pub struct TableLayout {
    pub cols: Vec<f64>,
    pub rows: Vec<f64>,
    pub pad: f64,
}

impl TableLayout {
    pub fn size(&self) -> [f64; 2] {
        [self.cols.iter().sum(), self.rows.iter().sum()]
    }
}

pub fn table_layout(cells: &[Vec<String>], style: &TextStyle, size: f64) -> TableLayout {
    let pad = size * 0.8;
    let n = cells.iter().map(|r| r.len()).max().unwrap_or(0).max(1);
    let line = text_box("Xg", style, size)[1];
    let mut cols = vec![size * 2.0; n];
    let mut rows = Vec::with_capacity(cells.len());
    for row in cells {
        let mut h = line;
        for (j, c) in row.iter().enumerate() {
            if c.trim().is_empty() {
                continue;
            }
            let b = text_box(c, style, size);
            cols[j] = cols[j].max(b[0]);
            h = h.max(b[1]);
        }
        rows.push(h + 2.0 * pad);
    }
    for c in &mut cols {
        *c += 2.0 * pad;
    }
    TableLayout { cols, rows, pad }
}

/// Tab-separated text (one row per line) as cells; trailing empty rows go.
pub fn parse_tsv(text: &str) -> Vec<Vec<String>> {
    let mut rows: Vec<Vec<String>> = text
        .lines()
        .map(|l| l.split('\t').map(|c| c.trim().to_string()).collect())
        .collect();
    while rows.last().is_some_and(|r| r.iter().all(|c| c.is_empty())) {
        rows.pop();
    }
    rows
}

/// Cells as tab-separated text (for editing a table).
pub fn to_tsv(cells: &[Vec<String>]) -> String {
    cells
        .iter()
        .map(|r| r.join("\t"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Pasted text as a table, if it looks like one: tab-separated (from a
/// spreadsheet) or a Markdown table. At most 200 rows and 40 columns.
pub fn table_from_text(text: &str) -> Option<Vec<Vec<String>>> {
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    if lines.is_empty() {
        return None;
    }
    let mut rows: Vec<Vec<String>> = if lines.iter().all(|l| l.trim_start().starts_with('|')) {
        lines
            .iter()
            .map(|l| {
                let t = l.trim();
                let t = t.strip_prefix('|').unwrap_or(t);
                let t = t.strip_suffix('|').unwrap_or(t);
                t.split('|')
                    .map(|c| c.trim().to_string())
                    .collect::<Vec<_>>()
            })
            // The |---|:--:| line under the header.
            .filter(|r: &Vec<String>| {
                !r.iter()
                    .all(|c| !c.is_empty() && c.chars().all(|ch| matches!(ch, '-' | ':' | ' ')))
            })
            .collect()
    } else if text.contains('\t') {
        parse_tsv(text)
    } else {
        return None;
    };
    rows.truncate(200);
    for r in &mut rows {
        r.truncate(40);
    }
    let cells: usize = rows.iter().map(|r| r.len()).sum();
    (cells >= 2).then_some(rows)
}

fn table_pieces(
    cells: &[Vec<String>],
    style: &TextStyle,
    g: &Geom,
    size: f64,
    seed: u32,
) -> Vec<Piece> {
    let lay = table_layout(cells, style, size);
    let [w, h] = lay.size();
    let (s, c) = g.rot.sin_cos();
    // Table-local (top-left origin) to frame units.
    let place = |x: f64, y: f64| {
        let (x, y) = (x - w * 0.5, y - h * 0.5);
        [g.center[0] + x * c - y * s, g.center[1] + x * s + y * c]
    };
    let [r, gg, bb, a] = style.color.to_le_bytes();
    let a = (a as u32 * style.opacity as u32) / 255;
    let strong = u32::from_le_bytes([r, gg, bb, a as u8]);
    let light = u32::from_le_bytes([r, gg, bb, (a * 2 / 5) as u8]);
    let line = |pts: Vec<[f64; 2]>, color: u32| Piece {
        pts,
        width: size * 0.07,
        brush: Brush::Marker,
        dash: Dash::Solid,
        color,
        bridges: vec![],
    };
    let mut out = Vec::new();
    // Inner lines first, so the frame and header rule draw over them.
    let mut x = 0.0;
    for cw in &lay.cols[..lay.cols.len() - 1] {
        x += cw;
        out.push(line(vec![place(x, 0.0), place(x, h)], light));
    }
    let mut y = 0.0;
    for (i, rh) in lay.rows[..lay.rows.len().saturating_sub(1)]
        .iter()
        .enumerate()
    {
        y += rh;
        let col = if i == 0 { strong } else { light };
        out.push(line(vec![place(0.0, y), place(w, y)], col));
    }
    out.push(line(
        vec![
            place(0.0, 0.0),
            place(w, 0.0),
            place(w, h),
            place(0.0, h),
            place(0.0, 0.0),
        ],
        strong,
    ));
    let mut y = 0.0;
    for (i, row) in cells.iter().enumerate() {
        let mut x = 0.0;
        for (j, cell) in row.iter().enumerate() {
            let cw = lay.cols[j];
            if !cell.trim().is_empty() {
                let b = text_box(cell, style, size);
                let x0 = match style.align {
                    Align::Left => x + lay.pad,
                    Align::Center => x + (cw - b[0]) * 0.5,
                    Align::Right => x + cw - lay.pad - b[0],
                };
                let cg = Geom {
                    center: place(x0 + b[0] * 0.5, y + lay.pad + b[1] * 0.5),
                    half: [b[0] * 0.5, b[1] * 0.5],
                    rot: g.rot,
                    pts: vec![],
                };
                let cseed = seed.wrapping_add((i * 131 + j) as u32);
                out.extend(text_pieces(cell, style, &cg, size, cseed));
            }
            x += cw;
        }
        y += lay.rows[i];
    }
    out
}

/// Room between a text box's edge and its words (frame units): some when
/// it has a border, none when it doesn't.
pub fn textbox_pad(g: &Geom, size: f64, border: bool) -> f64 {
    if border {
        (size * 0.6).min(g.half[0].abs().min(g.half[1].abs()) * 0.2)
    } else {
        0.0
    }
}

/// `text` wrapped to lines at most `w` wide (frame units) and the cap
/// height (at most `max`) at which those lines fit `h` too: (the lines
/// joined by newlines, the size). Words longer than a line are broken.
pub fn textbox_fit(text: &str, style: &TextStyle, w: f64, h: f64, max: f64) -> (String, f64) {
    let (w, h) = (w.max(1e-300), h.max(1e-300));
    let sp = style.spacing();
    let mut widths: HashMap<String, f64> = HashMap::new();
    let mut measure = |t: &str| -> f64 {
        if let Some(&v) = widths.get(t) {
            return v;
        }
        let v = font::layout_spaced(t, style.font, Align::Left, 0, sp).1[0];
        widths.insert(t.to_string(), v);
        v
    };
    // Layout units (a cap height is 6): a space, one line and each next one.
    let one = font::layout_spaced("Ag", style.font, Align::Left, 0, sp).1[1];
    let two = font::layout_spaced("Ag\nAg", style.font, Align::Left, 0, sp).1[1];
    let adv = (two - one).max(one * 0.5);
    let space = (measure("i i") - 2.0 * measure("i")).max(0.5);
    // Lines (and the widest) at most `limit` layout units wide.
    let mut wrap = |limit: f64| -> (Vec<String>, f64) {
        let mut lines = Vec::new();
        let mut widest: f64 = 0.0;
        for para in text.split('\n') {
            let mut line = String::new();
            let mut lw = 0.0;
            for word in para.split(' ').filter(|w| !w.is_empty()) {
                let ww = measure(word);
                if !line.is_empty() && lw + space + ww <= limit {
                    line.push(' ');
                    line.push_str(word);
                    lw += space + ww;
                    continue;
                }
                if !line.is_empty() {
                    widest = widest.max(lw);
                    lines.push(std::mem::take(&mut line));
                }
                if ww <= limit {
                    line = word.to_string();
                    lw = ww;
                    continue;
                }
                // Longer than a line: as many letters as fit, then on.
                let mut part = String::new();
                for c in word.chars() {
                    let mut next = part.clone();
                    next.push(c);
                    if !part.is_empty() && measure(&next) > limit {
                        widest = widest.max(measure(&part));
                        lines.push(std::mem::replace(&mut part, c.to_string()));
                    } else {
                        part = next;
                    }
                }
                lw = measure(&part);
                line = part;
            }
            widest = widest.max(lw);
            lines.push(line);
        }
        (lines, widest)
    };
    let fits = |n: usize, widest: f64, size: f64| {
        let u = size / 6.0;
        (one + (n.max(1) - 1) as f64 * adv) * u <= h * 0.995 && widest * u <= w * 1.001
    };
    let at = |size: f64, wrap: &mut dyn FnMut(f64) -> (Vec<String>, f64)| {
        let (lines, widest) = wrap(w / (size / 6.0) * 0.98);
        let ok = fits(lines.len(), widest, size);
        (lines, ok)
    };
    let (lines, ok) = at(max, &mut wrap);
    if ok {
        return (lines.join("\n"), max);
    }
    let (mut lo, mut hi) = (max * 1e-3, max);
    let mut best = None;
    for _ in 0..18 {
        let mid = (lo * hi).sqrt();
        let (lines, ok) = at(mid, &mut wrap);
        if ok {
            best = Some((lines, mid));
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let (lines, size) = best.unwrap_or_else(|| (at(lo, &mut wrap).0, lo));
    (lines.join("\n"), size)
}

/// A text box's strokes: its border, an unseen fill over the box (so it
/// can be picked anywhere inside it), and its words wrapped from the top.
fn textbox_pieces(
    text: &str,
    style: &TextStyle,
    g: &Geom,
    size: f64,
    border: Option<&(ShapeStyle, f64)>,
    seed: u32,
) -> Vec<Piece> {
    let mut out = Vec::new();
    if let Some((bs, bw)) = border {
        let mut bs = *bs;
        bs.kind = shapes::ShapeKind::Rect;
        let mut bg = g.clone();
        bg.pts.clear();
        out.extend(shapes::pieces(&bs, &bg, *bw, seed));
    }
    let box_pts = {
        let (s, c) = g.rot.sin_cos();
        [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]]
            .map(|[x, y]| {
                let (x, y) = (x * g.half[0], y * g.half[1]);
                [g.center[0] + x * c - y * s, g.center[1] + x * s + y * c]
            })
            .to_vec()
    };
    out.push(Piece {
        pts: box_pts,
        width: 0.0,
        brush: Brush::Fill,
        dash: Dash::Solid,
        color: 0,
        bridges: vec![],
    });
    if text.trim().is_empty() {
        return out;
    }
    let pad = textbox_pad(g, size, border.is_some());
    let (w, h) = (g.half[0].abs() * 2.0 - 2.0 * pad, g.half[1].abs() * 2.0 - 2.0 * pad);
    let (lines, fit) = textbox_fit(text, style, w, h, size);
    let b = text_box(&lines, style, fit);
    // The words' block, from the top, placed by the alignment.
    let dx = match style.align {
        Align::Left => -w * 0.5 + b[0] * 0.5,
        Align::Center => 0.0,
        Align::Right => w * 0.5 - b[0] * 0.5,
    };
    let dy = -h * 0.5 + b[1] * 0.5;
    let (s, c) = g.rot.sin_cos();
    let tg = Geom {
        center: [g.center[0] + dx * c - dy * s, g.center[1] + dx * s + dy * c],
        half: [b[0] * 0.5, b[1] * 0.5],
        rot: g.rot,
        pts: vec![],
    };
    out.extend(text_pieces(&lines, style, &tg, fit, seed));
    out
}

fn text_pieces(text: &str, style: &TextStyle, g: &Geom, size: f64, seed: u32) -> Vec<Piece> {
    let (marks, b) = font::layout_spaced(text, style.font, style.align, seed, style.spacing());
    let u = size / 6.0;
    let (s, c) = g.rot.sin_cos();
    // Text on a path: along its points, the baseline on the line.
    let along = (g.pts.len() >= 2).then(|| Along::new(&g.pts));
    let [r, gg, bb, a] = style.color.to_le_bytes();
    let color = u32::from_le_bytes([r, gg, bb, ((a as u32 * style.opacity as u32) / 255) as u8]);
    // Single-line fonts: pen width from the size (thinner for mono).
    let width = size * if style.font == 2 { 0.07 } else { 0.085 };
    let place = |p: &[f64; 2]| {
        if let Some(a) = &along {
            // Centred on the path when it is longer than the words.
            let start = match style.align {
                Align::Left => 0.0,
                Align::Center => (a.len - b[0] * u) * 0.5,
                Align::Right => a.len - b[0] * u,
            };
            return a.at(start + p[0] * u, (p[1] - 6.0) * u);
        }
        let (x, y) = ((p[0] - b[0] * 0.5) * u, (p[1] - b[1] * 0.5) * u);
        [g.center[0] + x * c - y * s, g.center[1] + x * s + y * c]
    };
    marks
        .into_iter()
        .map(|m| match m {
            Mark::Line(pts) => Piece {
                pts: pts.iter().map(place).collect(),
                width,
                brush: Brush::Marker,
                dash: Dash::Solid,
                color,
                bridges: vec![],
            },
            Mark::Fill(pts, bridges) => Piece {
                pts: pts.iter().map(place).collect(),
                width: 0.0,
                brush: Brush::Fill,
                dash: Dash::Solid,
                color,
                bridges,
            },
        })
        .collect()
}

/// A polyline measured along its length (text on a path).
struct Along {
    pts: Vec<[f64; 2]>,
    /// Length up to each point.
    at: Vec<f64>,
    len: f64,
}

impl Along {
    fn new(pts: &[[f64; 2]]) -> Self {
        let mut at = vec![0.0];
        for w in pts.windows(2) {
            let l =
                at.last().copied().unwrap_or(0.0) + (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]);
            at.push(l);
        }
        Along {
            pts: pts.to_vec(),
            len: *at.last().unwrap_or(&0.0),
            at,
        }
    }

    /// The point `s` along it (straight on past its ends), moved `off`
    /// to its left-hand side... y down: positive `off` is below the line.
    fn at(&self, s: f64, off: f64) -> [f64; 2] {
        let n = self.pts.len();
        let i = match self.at.iter().position(|&a| a > s) {
            Some(0) => 0,
            Some(i) => i - 1,
            None => n - 2,
        }
        .min(n - 2);
        let (a, b) = (self.pts[i], self.pts[i + 1]);
        let l = (self.at[i + 1] - self.at[i]).max(1e-300);
        let t = (s - self.at[i]) / l;
        let d = [(b[0] - a[0]) / l, (b[1] - a[1]) / l];
        let p = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
        // The normal of the direction, turned a quarter clockwise (y down).
        [p[0] - d[1] * off, p[1] + d[0] * off]
    }
}

/// Re-express object data given in camera units in the cell that fits it.
pub fn home(data: &ObjData, cam: &Camera) -> (CellAddr, ObjData) {
    let ext = data.extent();
    let (cell, _, side) = Scene::anchor_for_min(&cam.cell, &ext, 1e-12);
    let o = cell.origin_in(&cam.cell);
    let d = data.map(|p| [(p[0] - o[0]) / side, (p[1] - o[1]) / side], 1.0 / side);
    (cell, d)
}

/// Object data in camera units.
pub fn to_cam(cell: &CellAddr, data: &ObjData, cam: &Camera) -> ObjData {
    let (o, side) = frame(cell, cam);
    data.map(|p| [o[0] + p[0] * side, o[1] + p[1] * side], side)
}

/// Store a group's pieces as strokes, at draw orders spread over `z`
/// (lowest, highest). Returns the new stroke ids.
pub fn emit(scene: &mut Scene, cell: &CellAddr, data: &ObjData, z: (f64, f64)) -> Vec<u32> {
    let pieces = data.pieces();
    let n = pieces.len().max(1);
    let mut ids = Vec::with_capacity(pieces.len());
    for (i, p) in pieces.into_iter().enumerate() {
        if p.pts.is_empty() {
            continue;
        }
        let min = if p.brush == Brush::Fill {
            1e-12
        } else {
            p.width.max(1e-12)
        };
        let (anchor, local, side) = Scene::anchor_for_min(cell, &p.pts, min);
        // Fill polygons mark their contour joins with pressure -1.
        let mut pts: Vec<[f32; 4]> = local.iter().map(|l| [l[0], l[1], 1.0, 0.0]).collect();
        for &j in &p.bridges {
            if let Some(q) = pts.get_mut(j as usize) {
                q[2] = -1.0;
            }
        }
        let style = Style {
            width: (p.width / side) as f32,
            color: p.color,
            brush: p.brush,
            dash: p.dash,
            ext: None,
        };
        let zi = if n > 1 {
            z.0 + (z.1 - z.0) * i as f64 / (n - 1) as f64
        } else {
            z.0
        };
        ids.push(scene.add_stroke_at(&anchor, &pts, style, crate::uid::new(), zi));
    }
    ids
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shapes::ShapeKind;

    #[test]
    fn rotate_and_scale_ops() {
        let r = Op::Rotate {
            pivot: [1.0, 1.0],
            angle: std::f64::consts::FRAC_PI_2,
        };
        let p = r.apply([2.0, 1.0]);
        assert!((p[0] - 1.0).abs() < 1e-12 && (p[1] - 2.0).abs() < 1e-12);
        let s = Op::Scale {
            pivot: [0.0, 0.0],
            sx: 2.0,
            sy: 3.0,
            rot: 0.0,
        };
        assert_eq!(s.apply([1.0, 1.0]), [2.0, 3.0]);
    }

    #[test]
    fn emit_and_rehome_a_shape() {
        let cam = Camera::new(CellAddr::new(40, 5, 7), [0.5, 0.5], 800.0);
        let data = ObjData::Shape {
            style: ShapeStyle {
                kind: ShapeKind::Star,
                fill_style: shapes::FillStyle::Solid,
                ..Default::default()
            },
            geom: Geom {
                center: [0.5, 0.5],
                half: [0.1, 0.1],
                rot: 0.0,
                pts: vec![],
            },
            width: 0.004,
            seed: 3,
        };
        let (cell, local) = home(&data, &cam);
        assert!(
            cell.level >= 42,
            "a fifth of the camera cell anchors deeper"
        );
        let back = to_cam(&cell, &local, &cam);
        assert!((back.geom().center[0] - 0.5).abs() < 1e-9);
        let mut scene = Scene::new();
        let ids = emit(&mut scene, &cell, &local, (1.0, 2.0));
        assert!(ids.len() >= 2);
        assert!(ids
            .iter()
            .any(|&i| scene.strokes[i as usize].brush == Brush::Fill));
        let z: Vec<f64> = ids.iter().map(|&i| scene.strokes[i as usize].z).collect();
        assert!(z.windows(2).all(|w| w[0] <= w[1]) && z[0] == 1.0);
    }

    #[test]
    fn pasted_tables_parse() {
        let t = table_from_text("a\tb\n1\t2\n\n").unwrap();
        assert_eq!(t, vec![vec!["a", "b"], vec!["1", "2"]]);
        let md = table_from_text("| x | y |\n|---|:-:|\n| 1 | 2 |").unwrap();
        assert_eq!(md, vec![vec!["x", "y"], vec!["1", "2"]]);
        assert!(table_from_text("just words").is_none());
        assert_eq!(parse_tsv(&to_tsv(&t)), t);
    }

    #[test]
    fn tables_and_pictures_make_pieces() {
        let st = TextStyle::default();
        let cells = vec![
            vec!["Name".to_string(), "Qty".into()],
            vec!["Pens".into(), "3".into()],
        ];
        let lay = table_layout(&cells, &st, 0.05);
        let [w, h] = lay.size();
        assert!(w > 0.0 && h > 0.0 && lay.rows.len() == 2 && lay.cols.len() == 2);
        let g = Geom {
            center: [0.5, 0.5],
            half: [w * 0.5, h * 0.5],
            rot: 0.0,
            pts: vec![],
        };
        let table = ObjData::Table {
            cells,
            style: st,
            geom: g.clone(),
            size: 0.05,
            seed: 1,
        };
        // 1 inner column line, 1 header rule, the frame, then the letters.
        assert!(table.pieces().len() > 3);
        let pic = ObjData::Image {
            id: 7,
            geom: g,
            opacity: 255,
            crop: FULL_CROP,
            adjust: NO_ADJUST,
        };
        let p = pic.pieces();
        assert_eq!(p.len(), 1);
        assert_eq!(p[0].pts.len(), 4);
        assert_eq!(p[0].color, 0);
        let mut objs = Objects::default();
        objs.add(Group {
            cell: CellAddr::new(0, 0, 0),
            data: pic,
            strokes: vec![3],
        });
        assert_eq!(objs.image_of.get(&3), Some(&(7, 255, FULL_CROP)));
    }

    #[test]
    fn text_scales_with_resize() {
        let st = TextStyle::default();
        let half = text_box("Hello", &st, 0.06);
        let data = ObjData::Text {
            text: "Hello".into(),
            style: st,
            geom: Geom {
                center: [0.0, 0.0],
                half: [half[0] * 0.5, half[1] * 0.5],
                rot: 0.0,
                pts: vec![],
            },
            size: 0.06,
            seed: 1,
        };
        let big = data.edited(&Op::Scale {
            pivot: [0.0, 0.0],
            sx: 2.0,
            sy: 2.0,
            rot: 0.0,
        });
        match big {
            ObjData::Text { size, .. } => assert!((size - 0.12).abs() < 1e-12),
            _ => unreachable!(),
        }
        assert!(!data.pieces().is_empty());
    }
}
