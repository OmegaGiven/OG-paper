// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// Copyright (c) 2026 OmegaGiven and contributors

//! The settings page (the gear, top right): one long page that scrolls, a
//! heading per section, every setting on it, nothing behind another menu.
//! The search on top jumps to a setting and lights it up. What can be found,
//! and by which words, is in `settings.rs`: a new row here needs an entry
//! there.

use super::*;
use crate::settings;

/// How long a setting found by search stays lit (seconds).
const LIT: f64 = 2.6;

#[derive(Default)]
pub struct State {
    /// The page was open last frame.
    open: bool,
    query: String,
    /// What the search found, and the one Enter takes.
    hits: Vec<&'static str>,
    pick: usize,
    /// The list of what was found shows (until one is picked).
    listing: bool,
    /// Scroll to this setting (or section) on the next frame.
    jump: Option<&'static str>,
    /// The setting lit up, and since when.
    lit: Option<(&'static str, f64)>,
    /// The section at the top of the page.
    at: &'static str,
}

impl State {
    /// Go to setting (or section) `id` once the page is drawn.
    pub fn show(&mut self, id: &'static str) {
        self.jump = Some(id);
        self.lit = None;
        self.listing = false;
    }
}

/// The settings page, when it is open.
pub fn draw(ctx: &egui::Context, st: &mut UiState, actions: &mut Vec<Action>) {
    if st.menu != Menu::App {
        st.settings.open = false;
        return;
    }
    let opened = !std::mem::replace(&mut st.settings.open, true);
    if opened {
        st.settings.query.clear();
        st.settings.hits.clear();
        st.settings.listing = false;
        st.settings.at = settings::SECTIONS[0].0;
    }
    let to_top = opened && st.settings.jump.is_none();
    let screen = ctx.content_rect();
    // The whole screen on a phone; a page over the canvas elsewhere.
    let full = screen.width() < 600.0 || screen.height() < 480.0;
    let (outer, inner) = if full {
        (ctx.viewport_rect(), screen.shrink2(vec2(14.0, 10.0)))
    } else {
        let size = vec2(
            (screen.width() - 48.0).min(900.0),
            (screen.height() - 32.0).min(980.0),
        );
        let r = Rect::from_center_size(screen.center(), size);
        (r, r.shrink2(vec2(18.0, 16.0)))
    };
    egui::Area::new(Id::new("settings"))
        .order(Order::Foreground)
        .fixed_pos(outer.min)
        .constrain(false)
        .show(ctx, |ui| {
            ui.style_mut().visuals = egui::Visuals::light();
            ui.set_clip_rect(outer.expand(if full { 0.0 } else { 24.0 }));
            ui.allocate_exact_size(outer.size(), Sense::click());
            let p = ui.painter().clone();
            if full {
                p.rect_filled(outer, 0.0, FACE);
            } else {
                rect_shadow(&p, outer, 14.0);
                p.rect_filled(outer, 14.0, FACE);
                p.rect_stroke(
                    outer,
                    14.0,
                    Stroke::new(1.0, EDGE),
                    egui::StrokeKind::Inside,
                );
            }
            ui.scope_builder(egui::UiBuilder::new().max_rect(inner), |ui| {
                ui.set_clip_rect(outer);
                if st.touch_ui {
                    ui.spacing_mut().interact_size.y = 36.0;
                    ui.spacing_mut().button_padding = vec2(12.0, 7.0);
                }
                for f in [egui::TextStyle::Body, egui::TextStyle::Button] {
                    ui.style_mut()
                        .text_styles
                        .insert(f, egui::FontId::proportional(text_size(st)));
                }
                search_bar(ui, st, opened);
                ui.add_space(8.0);
                if st.settings.listing {
                    found(ui, st);
                    ui.add_space(6.0);
                }
                let nav = !full && inner.width() >= 700.0;
                let area = ui.available_rect_before_wrap();
                let left = if nav { 176.0 } else { 0.0 };
                if nav {
                    let r = Rect::from_min_size(area.min, vec2(left - 16.0, area.height()));
                    ui.scope_builder(egui::UiBuilder::new().max_rect(r), |ui| sections(ui, st));
                }
                let r = Rect::from_min_max(area.min + vec2(left, 0.0), area.max);
                ui.scope_builder(egui::UiBuilder::new().max_rect(r), |ui| {
                    let mut scroll = egui::ScrollArea::vertical()
                        .id_salt("settings_scroll")
                        .max_height(r.height())
                        .auto_shrink([false, false]);
                    if to_top {
                        scroll = scroll.vertical_scroll_offset(0.0);
                    }
                    scroll.show(ui, |ui| {
                        // Clear of the scroll bar.
                        ui.set_width(r.width() - 14.0);
                        page(ui, st, actions);
                        ui.add_space(r.height() * 0.4);
                    });
                });
            });
        });
}

fn text_size(st: &UiState) -> f32 {
    if st.touch_ui {
        15.0
    } else {
        14.0
    }
}

fn row_height(st: &UiState) -> f32 {
    if st.touch_ui {
        44.0
    } else {
        34.0
    }
}

/// The search field, and the button that closes the page.
fn search_bar(ui: &mut egui::Ui, st: &mut UiState, opened: bool) {
    let h = 36.0;
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
    let field = Rect::from_min_max(rect.min, rect.max - vec2(h + 8.0, 0.0));
    let p = ui.painter().clone();
    p.rect_filled(field, 10.0, CHIP_BG);
    // A magnifying glass.
    let c = pos2(field.left() + 19.0, field.center().y);
    let line = Stroke::new(1.8, Color32::from_gray(120));
    p.circle_stroke(c + vec2(-1.5, -1.5), 5.0, line);
    p.line_segment([c + vec2(2.2, 2.2), c + vec2(6.0, 6.0)], line);
    let text = Rect::from_min_max(field.min + vec2(34.0, 0.0), field.max - vec2(8.0, 0.0));
    let r = ui
        .scope_builder(
            egui::UiBuilder::new()
                .max_rect(text)
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
            |ui| {
                add_field(
                    ui,
                    egui::TextEdit::singleline(&mut st.settings.query)
                        .hint_text("Search settings")
                        .frame(egui::Frame::NONE)
                        .font(egui::FontId::proportional(16.0))
                        .desired_width(text.width()),
                )
            },
        )
        .inner;
    // Ready to type into (on a phone that would bring up the keyboard).
    if opened && !st.touch_ui && st.settings.jump.is_none() {
        r.request_focus();
    }
    if r.changed() {
        let q = st.settings.query.clone();
        st.settings.hits = settings::search(&q)
            .into_iter()
            .filter(|id| here(st, id))
            .take(6)
            .collect();
        st.settings.pick = 0;
        st.settings.listing = !q.trim().is_empty();
    }
    let n = st.settings.hits.len();
    let (up, down, enter, esc) = ui.input(|i| {
        (
            i.key_pressed(egui::Key::ArrowUp),
            i.key_pressed(egui::Key::ArrowDown),
            i.key_pressed(egui::Key::Enter),
            i.key_pressed(egui::Key::Escape),
        )
    });
    if r.has_focus() || r.lost_focus() {
        if st.settings.listing && n > 0 {
            if down {
                st.settings.pick = (st.settings.pick + 1) % n;
            }
            if up {
                st.settings.pick = (st.settings.pick + n - 1) % n;
            }
            if enter {
                let id = st.settings.hits[st.settings.pick];
                st.settings.show(id);
            }
        }
        if esc {
            if st.settings.query.is_empty() {
                st.menu = Menu::None;
            } else {
                st.settings.query.clear();
                st.settings.listing = false;
                r.request_focus();
            }
        }
    }
    let x = Rect::from_min_size(pos2(rect.right() - h, rect.top()), Vec2::splat(h));
    let close = ui.interact(x, Id::new("settings_close"), Sense::click());
    named(&close, "Close settings");
    if close.hovered() {
        p.rect_filled(x, 10.0, CHIP_BG);
    }
    for d in [vec2(5.5, 5.5), vec2(5.5, -5.5)] {
        p.line_segment([x.center() - d, x.center() + d], Stroke::new(1.8, INKY));
    }
    if close.clicked() {
        st.menu = Menu::None;
    }
}

/// What the search found: tap one (or Enter) to go to it.
fn found(ui: &mut egui::Ui, st: &mut UiState) {
    let h = row_height(st);
    let w = ui.available_width();
    if st.settings.hits.is_empty() {
        let (r, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
        ui.painter().text(
            r.left_center() + vec2(12.0, 0.0),
            Align2::LEFT_CENTER,
            "Nothing found",
            egui::FontId::proportional(text_size(st)),
            Color32::from_gray(120),
        );
        return;
    }
    ui.spacing_mut().item_spacing.y = 0.0;
    for (i, id) in st.settings.hits.clone().into_iter().enumerate() {
        let (label, section) = settings::name_of(id);
        let (r, resp) = ui.allocate_exact_size(vec2(w, h), Sense::click());
        named(&resp, format!("Go to {label}"));
        let p = ui.painter();
        if i == st.settings.pick || resp.hovered() {
            p.rect_filled(r, 9.0, HOVER);
        }
        p.text(
            r.left_center() + vec2(12.0, 0.0),
            Align2::LEFT_CENTER,
            label,
            egui::FontId::proportional(text_size(st)),
            INKY,
        );
        p.text(
            r.right_center() - vec2(12.0, 0.0),
            Align2::RIGHT_CENTER,
            section,
            egui::FontId::proportional(12.5),
            Color32::from_gray(120),
        );
        if resp.clicked() {
            st.settings.show(id);
        }
    }
}

const HOVER: Color32 = Color32::from_rgb(240, 238, 232);

/// The sections, down the left of a wide page: tap one to scroll to it.
fn sections(ui: &mut egui::Ui, st: &mut UiState) {
    ui.spacing_mut().item_spacing.y = 2.0;
    let h = if st.touch_ui { 40.0 } else { 30.0 };
    for (id, name) in settings::SECTIONS {
        if !here(st, id) {
            continue;
        }
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::click());
        named(&resp, format!("Section {name}"));
        // A setting just found says which section it is in.
        let at = st
            .settings
            .lit
            .and_then(|l| settings::SETTINGS.iter().find(|s| s.id == l.0))
            .map_or(st.settings.at, |s| s.section);
        let on = at == id;
        let p = ui.painter();
        if on || resp.hovered() {
            p.rect_filled(r, 8.0, if on { CHIP_BG } else { HOVER });
        }
        p.text(
            r.left_center() + vec2(10.0, 0.0),
            Align2::LEFT_CENTER,
            name,
            egui::FontId::proportional(if st.touch_ui { 14.5 } else { 13.5 }),
            if on { INKY } else { Color32::from_gray(95) },
        );
        if resp.clicked() {
            st.settings.show(id);
        }
    }
}

/// The command behind a setting, for those that are one.
fn command(id: &str) -> Option<AppItem> {
    Some(match id {
        "new" => AppItem::New,
        "open" => AppItem::Open,
        "save" => AppItem::Save,
        "saveas" => AppItem::SaveAs,
        "export" => AppItem::Export,
        "import" => AppItem::Import,
        "pages" => AppItem::Pages,
        "rulers" => AppItem::Rulers,
        "home" => AppItem::Home,
        "search" => AppItem::Search,
        "views" => AppItem::Bookmarks,
        "timeline" => AppItem::Timeline,
        "layers" => AppItem::Layers,
        "frames" => AppItem::Frames,
        "paste" => AppItem::Paste,
        "picture" => AppItem::Picture,
        "library" => AppItem::Library,
        "symbols" => AppItem::Symbols,
        "diagram" => AppItem::Diagram,
        "folder" => AppItem::Folder,
        "merge" => AppItem::Merge,
        "changes" => AppItem::Changes,
        "tour" => AppItem::Tour,
        _ => return None,
    })
}

/// Whether setting (or section) `id` is on the page in this build, now.
fn here(st: &UiState, id: &str) -> bool {
    if let Some(item) = command(id) {
        return st.app_items.contains(&item);
    }
    let live = st.live.is_some();
    match id {
        "recent" => st.local_pages.iter().any(|p| !p.current),
        "fullscreen" => cfg!(target_os = "android") || st.app_items.contains(&AppItem::FullScreen),
        "profile" => st.profile_choices.len() > 1,
        "relay" | "join" => !live,
        "account" | "sec.account" => {
            st.account.available || st.app_items.contains(&AppItem::Account)
        }
        _ => true,
    }
}

/// Draw a setting, scroll to it when it is wanted and light it up.
fn setting<R>(
    ui: &mut egui::Ui,
    st: &mut UiState,
    id: &'static str,
    add: impl FnOnce(&mut egui::Ui, &mut UiState) -> R,
) -> R {
    let under = ui.painter().add(Shape::Noop);
    let out = ui.vertical(|ui| add(ui, st));
    light(ui, st, under, id, out.response.rect);
    out.inner
}

fn light(
    ui: &egui::Ui,
    st: &mut UiState,
    under: egui::layers::ShapeIdx,
    id: &'static str,
    rect: Rect,
) {
    let now = ui.input(|i| i.time);
    if st.settings.jump == Some(id) {
        st.settings.jump = None;
        st.settings.lit = Some((id, now));
        ui.scroll_to_rect(rect, Some(egui::Align::Center));
    }
    let Some((_, since)) = st.settings.lit.filter(|l| l.0 == id) else {
        return;
    };
    let t = (now - since) / LIT;
    if t >= 1.0 {
        st.settings.lit = None;
        return;
    }
    // Steady, then fading over the last third.
    let a = ((1.0 - t) * 3.0).min(1.0) as f32;
    let r = rect.expand2(vec2(5.0, 3.0));
    let p = ui.painter();
    p.set(
        under,
        Shape::rect_filled(r, 10.0, ACCENT.gamma_multiply(0.14 * a)),
    );
    p.rect_stroke(
        r,
        10.0,
        Stroke::new(2.0, ACCENT.gamma_multiply(a)),
        egui::StrokeKind::Outside,
    );
    ui.ctx().request_repaint();
}

/// A section's heading (with, at its right, what it is about).
fn title(ui: &mut egui::Ui, st: &mut UiState, id: &'static str, about: &str) {
    let first = id == settings::SECTIONS[0].0;
    if !first {
        ui.add_space(22.0);
    }
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
    let p = ui.painter();
    if !first {
        p.hline(
            r.x_range(),
            r.top() - 11.0,
            Stroke::new(1.0, Color32::from_gray(226)),
        );
    }
    p.text(
        r.left_center() + vec2(2.0, 0.0),
        Align2::LEFT_CENTER,
        settings::name_of(id).0,
        egui::FontId::proportional(19.0),
        INKY,
    );
    if !about.is_empty() {
        p.with_clip_rect(Rect::from_min_max(pos2(r.left() + 80.0, r.top()), r.max))
            .text(
                r.right_center() - vec2(4.0, 0.0),
                Align2::RIGHT_CENTER,
                about,
                egui::FontId::proportional(13.5),
                Color32::from_gray(110),
            );
    }
    // The section being read: the last heading at or above the top.
    let top = ui.clip_rect().top();
    if first || r.top() <= top + 60.0 {
        st.settings.at = id;
    }
    if st.settings.jump == Some(id) {
        st.settings.jump = None;
        ui.scroll_to_rect(r, Some(egui::Align::TOP));
    }
    ui.add_space(4.0);
}

/// A row that is on or off; true when it was tapped.
fn toggle(ui: &mut egui::Ui, st: &UiState, label: &str, on: bool) -> bool {
    let (r, resp) =
        ui.allocate_exact_size(vec2(ui.available_width(), row_height(st)), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Checkbox, true, on, label));
    let p = ui.painter();
    if resp.hovered() {
        p.rect_filled(r, 8.0, HOVER);
    }
    p.text(
        r.left_center() + vec2(6.0, 0.0),
        Align2::LEFT_CENTER,
        label,
        egui::FontId::proportional(text_size(st)),
        INKY,
    );
    let k = if st.touch_ui { 1.2 } else { 1.0 };
    let pill = Rect::from_center_size(
        pos2(r.right() - 6.0 - 17.0 * k, r.center().y),
        vec2(34.0, 20.0) * k,
    );
    p.rect_filled(
        pill,
        10.0 * k,
        if on { ACCENT } else { Color32::from_gray(190) },
    );
    p.circle_filled(
        pill.center() + vec2(if on { 7.0 } else { -7.0 } * k, 0.0),
        7.5 * k,
        Color32::WHITE,
    );
    resp.clicked()
}

/// A row with its name at the left and controls at the right (added from
/// the right edge inwards).
fn with_controls(
    ui: &mut egui::Ui,
    st: &mut UiState,
    label: &str,
    add: impl FnOnce(&mut egui::Ui, &mut UiState),
) {
    let size = vec2(ui.available_width(), row_height(st));
    ui.allocate_ui_with_layout(
        size,
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.set_min_size(size);
            ui.add_space(6.0);
            ui.label(egui::RichText::new(label).color(INKY));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(4.0);
                add(ui, st);
            });
        },
    );
}

/// One of a few choices, at the right of a row.
fn choice(ui: &mut egui::Ui, st: &UiState, items: &[&str], cur: usize) -> Option<usize> {
    // The row runs from the right, so the choices go in backwards.
    let n = items.len();
    let back: Vec<&str> = items.iter().rev().copied().collect();
    segmented(ui, &back, n - 1 - cur, st.touch_ui).map(|i| n - 1 - i)
}

/// Buttons in even columns. `add` draws button i in the space it is given.
fn grid(
    ui: &mut egui::Ui,
    st: &mut UiState,
    n: usize,
    mut add: impl FnMut(&mut egui::Ui, &mut UiState, usize, Rect),
) {
    let gap = 8.0;
    let w = ui.available_width();
    let cols = ((w + gap) / (158.0 + gap)).floor().clamp(1.0, 4.0) as usize;
    let cell = vec2(
        (w - gap * (cols - 1) as f32) / cols as f32,
        if st.touch_ui { 46.0 } else { 40.0 },
    );
    let rows = n.div_ceil(cols);
    let (all, _) =
        ui.allocate_exact_size(vec2(w, rows as f32 * (cell.y + gap) - gap), Sense::hover());
    for i in 0..n {
        let at = all.min
            + vec2(
                (i % cols) as f32 * (cell.x + gap),
                (i / cols) as f32 * (cell.y + gap),
            );
        add(ui, st, i, Rect::from_min_size(at, cell));
    }
    ui.add_space(4.0);
}

/// One button of a grid: a picture, a name and (with a keyboard) its key.
fn button(
    ui: &mut egui::Ui,
    st: &mut UiState,
    id: &'static str,
    r: Rect,
    label: &str,
    on: bool,
    key: Option<&str>,
    icon: impl FnOnce(&egui::Painter, Pos2, f32, &mut UiState),
) -> bool {
    let under = ui.painter().add(Shape::Noop);
    let resp = ui.interact(r, Id::new(("setting", id)), Sense::click());
    named(&resp, label);
    let p = ui.painter().clone();
    p.rect_filled(r, 9.0, if resp.hovered() { HOVER } else { CHIP_BG });
    if on {
        p.rect_stroke(r, 9.0, Stroke::new(1.5, ACCENT), egui::StrokeKind::Inside);
    }
    icon(&p, pos2(r.left() + 21.0, r.center().y), 16.0, st);
    let clip = p.with_clip_rect(r.intersect(ui.clip_rect()));
    clip.text(
        pos2(r.left() + 40.0, r.center().y),
        Align2::LEFT_CENTER,
        label,
        egui::FontId::proportional(text_size(st)),
        INKY,
    );
    if let Some(k) = key.filter(|_| !st.touch_ui) {
        let c = st.keys.keys.get(k).cloned().flatten();
        if let Some(c) = c {
            clip.text(
                pos2(r.right() - 9.0, r.center().y),
                Align2::RIGHT_CENTER,
                c.label(),
                egui::FontId::proportional(11.0),
                Color32::from_gray(125),
            );
        }
    }
    light(ui, st, under, id, r);
    resp.clicked()
}

/// Commands as a grid of buttons, those there are here.
fn commands(
    ui: &mut egui::Ui,
    st: &mut UiState,
    actions: &mut Vec<Action>,
    ids: &[(&'static str, Option<&'static str>)],
) {
    let ids: Vec<_> = ids.iter().filter(|(id, _)| here(st, id)).collect();
    if ids.is_empty() {
        return;
    }
    grid(ui, st, ids.len(), |ui, st, i, r| {
        let (id, key) = *ids[i];
        let Some(item) = command(id) else { return };
        if button(ui, st, id, r, item.name(), false, key, |p, c, r, _| {
            app_icon(p, c, r, item)
        }) {
            st.menu = Menu::None;
            actions.push(item.action());
        }
    });
}

fn page(ui: &mut egui::Ui, st: &mut UiState, actions: &mut Vec<Action>) {
    ui.spacing_mut().item_spacing.y = 4.0;
    file(ui, st, actions);
    canvas(ui, st, actions);
    title(ui, st, "sec.insert", "");
    commands(
        ui,
        st,
        actions,
        &[
            ("paste", None),
            ("picture", Some("cmd.picture")),
            ("library", Some("cmd.library")),
            ("symbols", None),
        ],
    );
    appearance(ui, st, actions);
    tools(ui, st, actions);
    input(ui, st, actions);
    sharing(ui, st, actions);
    if here(st, "sec.account") {
        title(ui, st, "sec.account", "");
        account(ui, st, actions);
    }
    title(ui, st, "sec.plugins", "");
    setting(ui, st, "plugins", |ui, st| plugins(ui, st, actions));
    title(ui, st, "sec.keys", "");
    setting(ui, st, "keys", |ui, st| keys(ui, st, actions));
    title(ui, st, "sec.about", "");
    setting(ui, st, "version", |ui, st| {
        with_controls(ui, st, "OG Paper", |ui, _| {
            ui.label(env!("CARGO_PKG_VERSION"));
        });
    });
    commands(ui, st, actions, &[("tour", None)]);
}

fn file(ui: &mut egui::Ui, st: &mut UiState, actions: &mut Vec<Action>) {
    let name = st.file_name.trim_end_matches(".ogp").to_string();
    title(ui, st, "sec.file", &name);
    commands(
        ui,
        st,
        actions,
        &[
            ("new", Some("cmd.new")),
            ("open", Some("cmd.open")),
            ("save", Some("cmd.save")),
            ("saveas", Some("cmd.saveas")),
            ("export", Some("cmd.export")),
            ("import", Some("cmd.import")),
            ("pages", Some("cmd.pages")),
        ],
    );
    if !here(st, "recent") {
        return;
    }
    setting(ui, st, "recent", |ui, st| {
        ui.add_space(4.0);
        ui.label(
            egui::RichText::new("Recent")
                .size(12.5)
                .color(Color32::from_gray(110)),
        );
        ui.spacing_mut().item_spacing.y = 0.0;
        let pages: Vec<(usize, String, u64)> = st
            .local_pages
            .iter()
            .enumerate()
            .filter(|(_, p)| !p.current)
            .take(5)
            .map(|(i, p)| (i, p.name.clone(), p.changed))
            .collect();
        for (i, name, changed) in pages {
            let (r, resp) =
                ui.allocate_exact_size(vec2(ui.available_width(), row_height(st)), Sense::click());
            named(&resp, format!("Open {name}"));
            let p = ui.painter();
            if resp.hovered() {
                p.rect_filled(r, 8.0, HOVER);
            }
            let end = r.right() - 84.0;
            p.with_clip_rect(
                Rect::from_min_max(r.min, pos2(end, r.bottom())).intersect(ui.clip_rect()),
            )
            .text(
                r.left_center() + vec2(6.0, 0.0),
                Align2::LEFT_CENTER,
                &name,
                egui::FontId::proportional(text_size(st)),
                INKY,
            );
            p.text(
                r.right_center() - vec2(6.0, 0.0),
                Align2::RIGHT_CENTER,
                ago(changed),
                egui::FontId::proportional(12.0),
                Color32::from_gray(125),
            );
            if resp.clicked() {
                st.menu = Menu::None;
                actions.push(Action::OpenLocal(i));
            }
        }
    });
}

fn canvas(ui: &mut egui::Ui, st: &mut UiState, actions: &mut Vec<Action>) {
    title(ui, st, "sec.page", "");
    setting(ui, st, "paper", |ui, st| {
        with_controls(ui, st, "Paper", |ui, st| {
            let cur = match st.grid {
                GridMode::Off => 0,
                GridMode::Lines => 1,
                GridMode::Dots => 2,
            };
            if let Some(i) = choice(ui, st, &["Plain", "Grid", "Dots"], cur) {
                actions.push(Action::SetGrid(i as u8));
            }
        });
    });
    if here(st, "rulers")
        && setting(ui, st, "rulers", |ui, st| {
            toggle(ui, st, "Rulers", st.rulers)
        })
    {
        actions.push(Action::Rulers);
    }
    ui.add_space(4.0);
    commands(
        ui,
        st,
        actions,
        &[
            ("home", Some("cmd.home")),
            ("search", Some("cmd.search")),
            ("views", Some("cmd.bookmarks")),
            ("timeline", Some("cmd.timeline")),
            ("layers", None),
            ("frames", None),
        ],
    );
}

fn appearance(ui: &mut egui::Ui, st: &mut UiState, actions: &mut Vec<Action>) {
    title(ui, st, "sec.look", "");
    if setting(ui, st, "dark", |ui, st| {
        toggle(ui, st, "Dark mode", st.dark)
    }) {
        actions.push(Action::Dark);
    }
    setting(ui, st, "size", |ui, st| {
        with_controls(ui, st, "Size", |ui, st| {
            // From the right: bigger, normal, smaller.
            let more = ui.add_enabled(st.ui_scale < UI_SCALE_MAX - 1e-3, egui::Button::new("+"));
            named(&more, "Bigger");
            if more.on_hover_text("Bigger").clicked() {
                actions.push(Action::UiScale(1));
            }
            if ui
                .button(format!("{:.0}%", st.ui_scale * 100.0))
                .on_hover_text("Back to normal size")
                .clicked()
            {
                actions.push(Action::UiScale(0));
            }
            let less = ui.add_enabled(st.ui_scale > UI_SCALE_MIN + 1e-3, egui::Button::new("−"));
            named(&less, "Smaller");
            if less.on_hover_text("Smaller").clicked() {
                actions.push(Action::UiScale(-1));
            }
        });
    });
    if cfg!(target_os = "android") {
        if setting(ui, st, "fullscreen", |ui, st| {
            toggle(ui, st, "Full screen", st.fullscreen)
        }) {
            actions.push(Action::HideBars);
            st.message = Some("Full screen changes the next time OG Paper starts".into());
        }
    } else if here(st, "fullscreen")
        && setting(ui, st, "fullscreen", |ui, st| {
            toggle(ui, st, "Full screen", false)
        })
    {
        st.menu = Menu::None;
        actions.push(Action::FullScreen);
    }
    if setting(ui, st, "hints", |ui, st| {
        toggle(ui, st, "Helper text", st.hints)
    }) {
        actions.push(Action::Hints);
    }
    if setting(ui, st, "perf", |ui, st| {
        toggle(ui, st, "Frame time", st.perf)
    }) {
        actions.push(Action::Perf);
    }
}

fn tools(ui: &mut egui::Ui, st: &mut UiState, actions: &mut Vec<Action>) {
    title(ui, st, "sec.tools", "");
    setting(ui, st, "from", |ui, st| {
        with_controls(ui, st, "Tools from", |ui, st| {
            let cur = ToolsFrom::ALL
                .iter()
                .position(|t| *t == st.tools_from)
                .unwrap_or(0);
            if let Some(i) = choice(ui, st, &["Bar", "Reticle", "Hidden"], cur) {
                actions.push(Action::SetToolsFrom(ToolsFrom::ALL[i]));
            }
        });
    });
    if setting(ui, st, "panel", |ui, st| {
        toggle(ui, st, "Tool panel", !st.hide_panel)
    }) {
        actions.push(Action::ShowPanel);
    }
    if here(st, "diagram")
        && setting(ui, st, "diagram", |ui, st| {
            toggle(ui, st, "Diagram mode", st.diagram)
        })
    {
        actions.push(Action::Diagram);
    }
    setting(ui, st, "bars", |ui, st| {
        with_controls(ui, st, "Toolbars and inventory", |ui, st| {
            let r = ui.button("Open");
            named(&r, "Open toolbars and inventory");
            if r.clicked() {
                st.menu = Menu::None;
                st.bar_menu = true;
                st.bag_open = true;
            }
        });
    });
    setting(ui, st, "layout", |ui, st| {
        with_controls(ui, st, "Move the controls", |ui, _| {
            let r = ui.button("Edit");
            named(&r, "Edit layout");
            if r.clicked() {
                actions.push(Action::EditLayout);
            }
        });
    });
    // Whose tools and settings: this device's, or an account's.
    if here(st, "profile") {
        setting(ui, st, "profile", |ui, st| {
            with_controls(ui, st, "Whose tools", |_, _| {});
            for (i, (url, label)) in st.profile_choices.clone().iter().enumerate() {
                let r = ui
                    .horizontal(|ui| {
                        ui.add_space(6.0);
                        ui.radio(*url == st.profile_in_use, label.as_str())
                    })
                    .inner;
                named(&r, format!("Tools from {label}"));
                if r.clicked() && *url != st.profile_in_use {
                    actions.push(Action::UseProfile(i as u8));
                }
            }
        });
    }
    ui.add_space(4.0);
    const TOOL_IDS: [(&str, Tool, &str); 12] = [
        ("tool.pen", Tool::Pen, "tool.brush"),
        ("tool.texture", Tool::Texture, "tool.texture"),
        ("tool.highlighter", Tool::Highlighter, "tool.highlighter"),
        ("tool.bucket", Tool::Bucket, "tool.bucket"),
        ("tool.eraser", Tool::Eraser, "tool.eraser"),
        ("tool.select", Tool::Select, "tool.select"),
        ("tool.lasso", Tool::Lasso, "tool.lasso"),
        ("tool.shapes", Tool::Shapes, "tool.shapes"),
        ("tool.text", Tool::Text, "tool.text"),
        ("tool.write", Tool::Write, ""),
        ("tool.portal", Tool::Portal, "tool.portal"),
        ("tool.hand", Tool::Hand, "tool.hand"),
    ];
    grid(ui, st, TOOL_IDS.len(), |ui, st, i, r| {
        let (id, tool, key) = TOOL_IDS[i];
        let on = st.tool == tool;
        if button(ui, st, id, r, tool.name(), on, Some(key), |p, c, r, st| {
            let col = tool_color(st, tool);
            tool_icon(p, c, r, tool, col)
        }) {
            st.plugin_tool = None;
            st.tool = tool;
            if tool.brush().is_some() {
                st.last_ink = tool;
            }
            st.menu = Menu::None;
        }
    });
}

fn input(ui: &mut egui::Ui, st: &mut UiState, actions: &mut Vec<Action>) {
    title(ui, st, "sec.input", "");
    // The brush's own setting, as the tool panel has it.
    let on = if st.pen.advanced {
        st.pen.params.p_size > 0.0
    } else {
        st.pen.pressure
    };
    if setting(ui, st, "pressure", |ui, st| {
        toggle(ui, st, "Pen pressure", on)
    }) {
        st.pen.pressure = !on;
        st.pen.params.p_size = if on {
            0.0
        } else {
            ogpaper_core::BrushParams::default().p_size
        };
    }
    if setting(ui, st, "spell", |ui, st| {
        toggle(ui, st, "Spell check", st.spell)
    }) {
        actions.push(Action::Spell);
    }
}

/// A name, a text field and a button that uses it.
fn field_and_button(ui: &mut egui::Ui, text: &mut String, hint: &str, button: &str) -> bool {
    ui.horizontal(|ui| {
        ui.add_space(6.0);
        let w = (ui.available_width() - 132.0).max(80.0);
        let r = add_field(
            ui,
            egui::TextEdit::singleline(text)
                .hint_text(hint)
                .desired_width(w),
        );
        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        (ui.button(button).clicked() || enter) && !text.trim().is_empty()
    })
    .inner
}

fn sharing(ui: &mut egui::Ui, st: &mut UiState, actions: &mut Vec<Action>) {
    title(ui, st, "sec.share", "");
    setting(ui, st, "live.name", |ui, st| {
        with_controls(ui, st, "Your name", |ui, st| {
            let name = st.name_text.get_or_insert_with(crate::presence::my_name);
            let r = add_field(ui, egui::TextEdit::singleline(name).desired_width(180.0));
            if r.lost_focus() {
                actions.push(Action::SetName);
            }
        });
    });
    match st.live.clone() {
        None => {
            let web = cfg!(target_arch = "wasm32");
            setting(ui, st, "live", |ui, st| {
                with_controls(ui, st, "Share live", |ui, st| {
                    if web {
                        if ui
                            .button("Host in this browser")
                            .on_hover_text("Invite people with one-time links; keep this tab open")
                            .clicked()
                        {
                            st.menu = Menu::None;
                            actions.push(Action::RtcPanel);
                        }
                    } else if ui
                        .button("Host this canvas")
                        .on_hover_text("Others join with a link; everyone keeps a copy")
                        .clicked()
                    {
                        actions.push(Action::HostStart);
                    }
                });
            });
            setting(ui, st, "relay", |ui, st| {
                let relay = st.relay_text.get_or_insert_with(|| {
                    crate::prefs::load()
                        .get("relay")
                        .cloned()
                        .unwrap_or_else(|| "ws://localhost:8993".into())
                });
                if field_and_button(ui, relay, "Relay address", "Share via relay") {
                    actions.push(Action::RelayShare);
                }
            });
            setting(ui, st, "join", |ui, st| {
                if field_and_button(ui, &mut st.join_text, "Paste a link to join", "Join") {
                    actions.push(Action::Join);
                }
            });
        }
        Some(info) => setting(ui, st, "live", |ui, st| live(ui, st, &info, actions)),
    }
    ui.add_space(8.0);
    setting(ui, st, "connect", |ui, st| connect(ui, st, actions));
    ui.add_space(4.0);
    if here(st, "folder")
        && setting(ui, st, "folder", |ui, st| {
            toggle(ui, st, "Sync folder", st.folder_on)
        })
    {
        st.menu = Menu::None;
        actions.push(Action::SyncFolder);
    }
    ui.add_space(4.0);
    commands(
        ui,
        st,
        actions,
        &[
            ("merge", Some("cmd.merge")),
            ("changes", Some("cmd.changes")),
        ],
    );
}

/// Shared now: who is here, the links, and a way out.
fn live(ui: &mut egui::Ui, st: &mut UiState, info: &LiveInfo, actions: &mut Vec<Action>) {
    let from_right = egui::Layout::right_to_left(egui::Align::Center);
    ui.label(egui::RichText::new(&info.state).strong());
    if info.view_only {
        ui.label(egui::RichText::new("View only").small().weak());
    }
    if info.view_only && info.can_sign_in {
        let w = ui.available_width();
        add_field(
            ui,
            egui::TextEdit::singleline(&mut st.sign_in.0)
                .hint_text("User name")
                .desired_width(w),
        );
        let pw = add_field(
            ui,
            egui::TextEdit::singleline(&mut st.sign_in.1)
                .hint_text("Password")
                .password(true)
                .desired_width(w),
        );
        let enter = pw.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if (ui.button("Sign in").clicked() || enter) && !st.sign_in.0.trim().is_empty() {
            actions.push(Action::ServerSignIn);
        }
    }
    if info.people.is_empty() {
        ui.label(egui::RichText::new("Nobody else yet").small().weak());
    }
    for (peer, who) in &info.people {
        ui.horizontal(|ui| {
            ui.label(who);
            ui.with_layout(from_right, |ui| {
                if ui
                    .small_button("Follow")
                    .on_hover_text("Ride along with their view")
                    .clicked()
                {
                    actions.push(Action::GoToPeer(*peer, true));
                }
                if ui.small_button("Go to").clicked() {
                    actions.push(Action::GoToPeer(*peer, false));
                }
            });
        });
    }
    for (what, link) in &info.links {
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(what).small());
            ui.with_layout(from_right, |ui| {
                if ui.small_button("Copy").clicked() {
                    ui.ctx().copy_text(link.clone());
                }
            });
        });
        ui.label(egui::RichText::new(link).small().monospace().weak());
    }
    if info.hosting {
        with_controls(ui, st, "When edits clash", |ui, st| {
            let items = ["Newest wins", "Host wins", "Guest wins"];
            if let Some(i) = choice(ui, st, &items, (info.policy as usize).min(2)) {
                actions.push(Action::SetPolicy(i as u8));
            }
        });
    }
    ui.horizontal(|ui| {
        if cfg!(target_arch = "wasm32") && info.hosting && ui.button("Invite someone…").clicked()
        {
            st.menu = Menu::None;
            actions.push(Action::RtcPanel);
        }
        let can_rotate = info.hosting || (!info.links.is_empty() && !info.view_only);
        if can_rotate
            && ui
                .button("New links")
                .on_hover_text("Links handed out so far stop working (people need the new ones)")
                .clicked()
        {
            actions.push(Action::NewLinks);
        }
        if ui
            .button(if info.hosting {
                "Stop hosting"
            } else {
                "Leave"
            })
            .clicked()
        {
            actions.push(Action::NetStop);
        }
    });
}

/// Connect to server: its address or link and, to draw and organise, an
/// account there.
fn connect(ui: &mut egui::Ui, st: &mut UiState, actions: &mut Vec<Action>) {
    ui.horizontal(|ui| {
        ui.add_space(6.0);
        ui.label("Connect to server");
    });
    ui.horizontal(|ui| {
        ui.add_space(6.0);
        let w = ui.available_width() - 8.0;
        add_field(
            ui,
            egui::TextEdit::singleline(&mut st.connect_addr)
                .hint_text("Server address or link")
                .desired_width(w),
        );
    });
    ui.horizontal(|ui| {
        ui.add_space(6.0);
        let w = ((ui.available_width() - 110.0) * 0.5 - 14.0).max(70.0);
        add_field(
            ui,
            egui::TextEdit::singleline(&mut st.sign_in.0)
                .hint_text("User name")
                .desired_width(w),
        );
        let pw = add_field(
            ui,
            egui::TextEdit::singleline(&mut st.sign_in.1)
                .hint_text("Password")
                .password(true)
                .desired_width(w),
        );
        let enter = pw.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let go = ui.add(
            egui::Button::new(egui::RichText::new("Connect").color(Color32::WHITE)).fill(ACCENT),
        );
        if (go.clicked() || enter) && !st.connect_addr.trim().is_empty() {
            actions.push(Action::ConnectServer);
        }
    });
}

fn account(ui: &mut egui::Ui, st: &mut UiState, actions: &mut Vec<Action>) {
    if st.account.available {
        setting(ui, st, "account", |ui, st| account_section(ui, st, actions));
        return;
    }
    // The web page has its own panel for it.
    let item = AppItem::Account;
    grid(ui, st, 1, |ui, st, _, r| {
        if button(
            ui,
            st,
            "account",
            r,
            item.name(),
            false,
            None,
            |p, c, r, _| app_icon(p, c, r, item),
        ) {
            st.menu = Menu::None;
            actions.push(item.action());
        }
    });
}

fn plugins(ui: &mut egui::Ui, st: &mut UiState, actions: &mut Vec<Action>) {
    for (i, p) in st.plugins.iter().enumerate() {
        ui.horizontal(|ui| {
            ui.add_space(6.0);
            ui.label(egui::RichText::new(&p.name).strong())
                .on_hover_text(&p.info);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button("Remove").clicked() {
                    actions.push(Action::PluginRemove(i));
                }
            });
        });
        if !p.asks.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new(format!("Asks to use {}", p.asks.join(", ")))
                        .small()
                        .color(if p.allowed {
                            Color32::from_rgb(30, 130, 80)
                        } else {
                            ACCENT
                        }),
                );
                if p.allowed {
                    if ui.small_button("Stop allowing").clicked() {
                        actions.push(Action::PluginAllow(i, false));
                    }
                } else if ui.small_button("Allow").clicked() {
                    actions.push(Action::PluginAllow(i, true));
                }
            });
        }
        ui.horizontal_wrapped(|ui| {
            ui.add_space(6.0);
            for b in &p.buttons {
                if ui.button(&b.label).clicked() {
                    st.menu = Menu::None;
                    actions.push(if b.place {
                        Action::PluginArm(i, b.id)
                    } else {
                        Action::PluginPress(i, b.id)
                    });
                }
            }
        });
        ui.add_space(6.0);
    }
    ui.horizontal_wrapped(|ui| {
        ui.add_space(6.0);
        for (i, (name, installed)) in st.plugins_bundled.iter().enumerate() {
            if !installed && ui.button(format!("Install {name}")).clicked() {
                actions.push(Action::PluginInstallBundled(i));
            }
        }
        if ui
            .button("Install plugin or pack…")
            .on_hover_text("A plugin (.wasm) adds buttons; a pack (.ogpack) adds toolbars, tools, brushes and stickers")
            .clicked()
        {
            actions.push(Action::PluginInstall);
        }
        if ui
            .button("Share my toolbars")
            .on_hover_text("Save your toolbars and inventory as a pack others can install")
            .clicked()
        {
            actions.push(Action::PackExport);
        }
    });
}

/// Keys that can't be changed.
const FIXED_KEYS: [(&str, &str); 12] = [
    ("Quick bar slots", "1 – 9"),
    ("Toolbars", "Alt+1 – 9"),
    ("Next, previous toolbar", "[ ]"),
    ("Copy, cut, paste", "Ctrl+C X V"),
    ("Select all", "Ctrl+A"),
    ("Duplicate", "Ctrl+D"),
    ("Redo", "Ctrl+Y"),
    ("Delete", "Delete"),
    ("Nudge", "Arrows"),
    ("Close, deselect", "Esc"),
    ("Home", "Home"),
    ("Pan", "Space"),
];

fn keys(ui: &mut egui::Ui, st: &mut UiState, actions: &mut Vec<Action>) {
    let mut changed = false;
    let mut group = "";
    for b in crate::hotkeys::bindings() {
        if b.group != group {
            group = b.group;
            ui.add_space(6.0);
            ui.label(egui::RichText::new(group).strong());
        }
        with_controls(ui, st, &b.label, |ui, st| {
            let none = ui.small_button("×");
            if none.on_hover_text("No key").clicked() {
                st.keys.set(&b.id, None);
                changed = true;
            }
            let waiting = st.key_capture.as_deref() == Some(b.id.as_str());
            let text = if waiting {
                "press a key…".to_string()
            } else {
                st.keys
                    .keys
                    .get(&b.id)
                    .cloned()
                    .flatten()
                    .map_or("—".to_string(), |c| c.label())
            };
            let key = ui.add_sized([96.0, 22.0], egui::Button::selectable(waiting, text));
            if key.clicked() {
                st.key_capture = if waiting { None } else { Some(b.id.clone()) };
            }
        });
    }
    ui.add_space(6.0);
    ui.label(egui::RichText::new("Fixed").strong());
    for (what, key) in FIXED_KEYS {
        with_controls(ui, st, what, |ui, _| {
            ui.weak(key);
        });
    }
    if ui.button("Reset all").clicked() {
        st.keys.reset();
        changed = true;
    }
    if changed {
        actions.push(Action::SaveKeys);
    }
}
