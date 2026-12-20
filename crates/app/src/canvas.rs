//! The map canvas: draws the scene, handles selection (click, Ctrl/Shift+click,
//! selection box), dragging topics, fold buttons, panning, zooming and
//! editing titles inside their bubbles.

use bw_core::layout::{junction, layout_sheet, link_badge_rect, Layout, Measure, Side, LINK_BADGE_PAD};
use bw_core::model::{LayoutKind, TopicId};
use bw_core::scene::{self, Shape, LINE_HEIGHT};
use bw_core::theme;
use bw_core::vault::{self, LinkTarget};
use eframe::egui::{
    self, epaint::CubicBezierShape, text::CCursor, text::CCursorRange, Align, Align2, Color32, CursorIcon, FontId,
    Key, Margin, Modifiers, PointerButton, Pos2, Rect, Rounding, Sense, Stroke, Vec2,
};

use crate::{c32, App, Area, TopicDrag, TITLE_EDIT_ID};

const MIN_ZOOM: f32 = 0.1;
const MAX_ZOOM: f32 = 4.0;

/// Measures titles with egui's own fonts so boxes fit what we draw.
pub struct EguiMeasure<'a>(pub &'a egui::Context);

impl Measure for EguiMeasure<'_> {
    fn measure(&self, text: &str, size: f32, bold: bool) -> (f32, f32) {
        let g = self.0.fonts(|f| f.layout_no_wrap(text.to_string(), FontId::proportional(size), Color32::WHITE));
        let lines = text.split('\n').count().max(1) as f32;
        let w = g.size().x * if bold { 1.04 } else { 1.0 };
        (w + 2.0, (lines * size * LINE_HEIGHT).max(g.size().y))
    }
}

pub fn central(app: &mut App, ctx: &egui::Context) {
    let bg = c32(theme::by_name(&app.ed.sheet().theme).background);
    egui::CentralPanel::default().frame(egui::Frame::none().fill(bg)).show(ctx, |ui| show(app, ui));
}

struct View {
    center: Pos2,
    offset: Vec2,
    zoom: f32,
}

impl View {
    fn to_screen(&self, x: f32, y: f32) -> Pos2 {
        self.center + self.offset + Vec2::new(x, y) * self.zoom
    }
    fn to_map(&self, p: Pos2) -> (f32, f32) {
        let v = (p - self.center - self.offset) / self.zoom;
        (v.x, v.y)
    }
    fn rect(&self, r: &bw_core::layout::Rect) -> Rect {
        Rect::from_min_max(self.to_screen(r.x, r.y), self.to_screen(r.right(), r.bottom()))
    }
}

/// The round button where a topic's branches meet: click to fold or unfold.
struct Fold {
    id: TopicId,
    center: Pos2,
    collapsed: bool,
    /// Expanded fold buttons only appear near the pointer or on selected topics.
    visible: bool,
    color: Color32,
}

/// Clickable `↗` badge on a topic that links to another map or URL.
struct LinkBadge {
    rect: Rect,
    link: String,
}

fn link_badges(app: &App, layout: &Layout, view: &View) -> Vec<LinkBadge> {
    layout
        .nodes
        .iter()
        .filter_map(|n| {
            let t = app.ed.topic(&n.id)?;
            let link = t.effective_link()?;
            let rect = view.rect(&link_badge_rect(n.rect, !t.labels.is_empty()));
            Some(LinkBadge { rect, link })
        })
        .collect()
}

fn link_tooltip(app: &App, raw: &str) -> String {
    match vault::resolve_link(raw, app.path.as_deref(), app.vault.root(), &app.vault.files) {
        Some(LinkTarget::ExternalUrl(url)) => format!("Open URL: {url}"),
        Some(LinkTarget::InMapHeading(h)) => format!("Jump to topic: #{h}"),
        Some(LinkTarget::MapFile { path, heading, exists }) => {
            let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            let suffix = heading.map(|h| format!(" → #{h}")).unwrap_or_default();
            if exists {
                format!("Open map: {name}{suffix}")
            } else {
                format!("Create & open: {name}{suffix}")
            }
        }
        None => format!("Link: {raw}"),
    }
}

fn fit(app: &mut App, layout: &Layout, canvas: Rect) {
    let b = layout.bounds.expand(40.0);
    let zoom = (canvas.width() / b.w).min(canvas.height() / b.h).clamp(MIN_ZOOM, 1.2);
    app.cam.zoom = zoom;
    app.cam.offset = -Vec2::new(b.cx(), b.cy()) * zoom;
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    let layout = layout_sheet(app.ed.sheet(), &EguiMeasure(&ctx));
    let (canvas, resp) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());

    // Fit on request, and keep fitting while the window settles or is resized
    // until the user pans or zooms.
    if app.fit_pending || (app.auto_fit && canvas.size() != app.last_canvas) {
        fit(app, &layout, canvas);
        app.fit_pending = false;
        app.auto_fit = true;
    }
    app.last_canvas = canvas.size();

    // ---- input -----------------------------------------------------------
    let view = View { center: canvas.center(), offset: app.cam.offset, zoom: app.cam.zoom };
    let hit_at = |p: Pos2| {
        let (x, y) = view.to_map(p);
        layout.hit(x, y).map(|n| n.id.clone())
    };
    let root_id = app.ed.root().id.clone();
    let mods = ctx.input(|i| i.modifiers);
    let hover = ctx.input(|i| i.pointer.hover_pos()).filter(|p| canvas.contains(*p));

    let folds = fold_buttons(app, &layout, &view, hover);
    let fold_r = fold_radius(view.zoom);
    let fold_at = |p: Pos2| folds.iter().find(|f| f.visible && p.distance(f.center) <= fold_r + 3.0).map(|f| f.id.clone());
    let badges = link_badges(app, &layout, &view);
    let badge_at = |p: Pos2| badges.iter().find(|b| b.rect.expand(3.0).contains(p)).map(|b| b.link.clone());

    if resp.clicked() || resp.secondary_clicked() || resp.double_clicked() {
        app.area = Area::Map;
        let p = resp.interact_pointer_pos();
        let fold = p.and_then(fold_at);
        let badge_link = if resp.clicked() { p.and_then(badge_at) } else { None };
        if let Some(id) = fold {
            if resp.clicked() {
                app.end_edit(&ctx, true);
                app.ed.toggle_collapsed(&id);
                // Don't leave the selection on topics that just got hidden.
                let hidden = |s: &TopicId| *s != id && app.ed.topic(&id).is_some_and(|t| t.collapsed && t.contains(s));
                if app.selection().iter().any(hidden) {
                    app.select(id);
                    app.reveal_map = false;
                }
            }
        } else if let Some(link) = badge_link {
            app.end_edit(&ctx, true);
            app.follow_link(&ctx, &link);
        } else {
            match p.and_then(hit_at) {
                Some(id) => {
                    if app.editing.as_ref().is_some_and(|e| e.id != id) {
                        app.end_edit(&ctx, true);
                    }
                    if resp.clicked() && mods.command {
                        app.toggle_select(id);
                    } else if resp.clicked() && mods.shift {
                        app.select_many(vec![id], true);
                    } else if resp.secondary_clicked() && app.is_selected(&id) {
                        // Keep a multi-selection for the context menu.
                    } else {
                        let only_this = app.selected == id && app.multi.is_empty();
                        app.select(id.clone());
                        if resp.double_clicked() {
                            app.begin_edit(id, Area::Map, None);
                        } else if resp.clicked() && only_this && app.editing.is_none() {
                            // Clicking the selected topic again edits it in place.
                            let title = app.ed.topic(&id).map(|t| t.title.clone()).unwrap_or_default();
                            app.begin_edit(id, Area::Map, Some(title));
                        }
                    }
                    app.reveal_map = false;
                }
                None => {
                    app.end_edit(&ctx, true);
                    if resp.clicked() && !mods.command && !mods.shift {
                        app.multi.clear();
                    }
                }
            }
        }
    }

    // Left-drag: on a topic moves it (and the rest of the selection), on the
    // root or the background... root pans, background draws a selection box.
    if resp.drag_started_by(PointerButton::Primary) {
        if let Some(origin) = ctx.input(|i| i.pointer.press_origin()) {
            if fold_at(origin).is_some() || badge_at(origin).is_some() {
                // a press on a fold or link button that moved a little: ignore
            } else if let Some(id) = hit_at(origin) {
                if id == root_id {
                    app.pan_drag = true;
                } else if app.editing.as_ref().is_none_or(|e| e.id != id) {
                    app.end_edit(&ctx, true);
                    if !app.is_selected(&id) {
                        app.select(id.clone());
                    }
                    app.topic_drag = Some(TopicDrag { id, pos: origin });
                }
            } else {
                app.end_edit(&ctx, true);
                app.marquee = Some(origin);
            }
        }
    }
    if let Some(d) = &mut app.topic_drag {
        if let Some(p) = ctx.pointer_interact_pos() {
            d.pos = p;
        }
        ctx.set_cursor_icon(CursorIcon::Grabbing);
    } else if app.pan_drag || resp.dragged_by(PointerButton::Secondary) || resp.dragged_by(PointerButton::Middle) {
        app.cam.offset += resp.drag_delta();
        app.auto_fit = false;
        ctx.set_cursor_icon(CursorIcon::Grabbing);
    }

    // Drop target: a topic under the pointer that isn't selected or inside
    // the dragged topic.
    let drop_target = app.topic_drag.as_ref().and_then(|d| {
        let target = hit_at(d.pos)?;
        let dragged = app.ed.topic(&d.id)?;
        (!dragged.contains(&target) && !app.is_selected(&target)).then_some(target)
    });

    // Selection box.
    let mut marquee_rect = None;
    if let Some(start) = app.marquee {
        let cur = ctx.pointer_interact_pos().unwrap_or(start);
        let r = Rect::from_two_pos(start, cur);
        marquee_rect = Some(r);
        if resp.drag_stopped() || !ctx.input(|i| i.pointer.primary_down()) {
            let ids: Vec<TopicId> =
                layout.nodes.iter().filter(|n| view.rect(&n.rect).intersects(r)).map(|n| n.id.clone()).collect();
            let add = mods.command || mods.shift;
            if !ids.is_empty() {
                app.select_many(ids, add);
                app.area = Area::Map;
            } else if !add {
                app.multi.clear();
            }
            app.marquee = None;
            marquee_rect = None;
        }
    }

    if resp.drag_stopped() {
        app.pan_drag = false;
        if let Some(d) = app.topic_drag.take() {
            if let Some(target) = &drop_target {
                if app.multi.is_empty() {
                    let n = app.ed.topic(target).map(|t| t.children.len()).unwrap_or(0);
                    if app.ed.move_topic(&d.id, target, n) {
                        app.set_status(&ctx, "Moved topic");
                    }
                } else {
                    let moved = app.ed.move_many(&app.selection(), target);
                    if moved > 0 {
                        app.set_status(&ctx, format!("Moved {moved} topics"));
                    }
                }
            }
        }
    }

    if resp.hovered() {
        let (zoom_delta, scroll, pointer) = ctx.input(|i| (i.zoom_delta(), i.smooth_scroll_delta, i.pointer.hover_pos()));
        if zoom_delta != 1.0 {
            let anchor = pointer.unwrap_or(canvas.center());
            zoom_about(app, &view, anchor, app.cam.zoom * zoom_delta);
            app.auto_fit = false;
        } else if scroll != Vec2::ZERO {
            app.cam.offset += scroll;
            app.auto_fit = false;
        }
        if app.topic_drag.is_none() && (hover.and_then(fold_at).is_some() || hover.and_then(badge_at).is_some()) {
            ctx.set_cursor_icon(CursorIcon::PointingHand);
        }
    }

    resp.context_menu(|ui| topic_menu(app, ui));

    // ---- draw ------------------------------------------------------------
    if app.ed.revision != app.map_rev {
        app.map_rev = app.ed.revision;
        app.reveal_map = true;
    }
    if app.reveal_map {
        if let Some(n) = layout.node(&app.selected) {
            let r = view.rect(&n.rect);
            let inner = canvas.shrink(30.0);
            let mut d = Vec2::ZERO;
            if r.left() < inner.left() {
                d.x = inner.left() - r.left();
            } else if r.right() > inner.right() {
                d.x = (inner.right() - r.right()).max(inner.left() - r.left());
            }
            if r.top() < inner.top() {
                d.y = inner.top() - r.top();
            } else if r.bottom() > inner.bottom() {
                d.y = (inner.bottom() - r.bottom()).max(inner.top() - r.top());
            }
            app.cam.offset += d;
        }
        app.reveal_map = false;
    }
    let view = View { center: canvas.center(), offset: app.cam.offset, zoom: app.cam.zoom };
    // Positions may have moved with the camera.
    let folds = fold_buttons(app, &layout, &view, hover);
    let badges = link_badges(app, &layout, &view);
    let accent = app.accent();

    // The title being edited is drawn by the text editor, not the scene.
    let editing_map = app.editing.as_ref().filter(|e| e.area == Area::Map).and_then(|e| {
        let n = layout.node(&e.id)?;
        Some((n.rect, app.ed.topic(&e.id)?.title.clone()))
    });

    let painter = ui.painter_at(canvas);
    let sc = scene::build(app.ed.sheet(), &layout);
    painter.rect_filled(canvas, 0.0, c32(sc.background));
    let z = view.zoom;
    for shape in &sc.shapes {
        match shape {
            Shape::Rect { rect, radius, fill, stroke, stroke_w } => {
                let r = view.rect(rect);
                if !r.intersects(canvas) {
                    continue;
                }
                painter.rect(r, Rounding::same(radius * z), c32(*fill), Stroke::new(stroke_w * z, c32(*stroke)));
            }
            Shape::Poly { points, fill, stroke, stroke_w } => {
                let pts: Vec<Pos2> = points.iter().map(|(x, y)| view.to_screen(*x, *y)).collect();
                if !Rect::from_points(&pts).intersects(canvas) {
                    continue;
                }
                painter.add(egui::Shape::convex_polygon(pts, c32(*fill), Stroke::new(stroke_w * z, c32(*stroke))));
            }
            Shape::Line { points, color, width } => {
                let pts: Vec<Pos2> = points.iter().map(|(x, y)| view.to_screen(*x, *y)).collect();
                painter.add(egui::Shape::line(pts, Stroke::new(width * z, c32(*color))));
            }
            Shape::Cubic { p, color, width } => {
                let pts = p.map(|(x, y)| view.to_screen(x, y));
                painter.add(CubicBezierShape::from_points_stroke(
                    pts,
                    false,
                    Color32::TRANSPARENT,
                    Stroke::new(width * z, c32(*color)),
                ));
            }
            Shape::Text { cx, cy, lines, size, color, bold, .. } => {
                if let Some((r, title)) = &editing_map {
                    if r.contains(*cx, *cy) && lines.join("\n") == *title {
                        continue;
                    }
                }
                let px = size * z;
                if px < 3.0 {
                    continue;
                }
                let lh = size * LINE_HEIGHT;
                let top = cy - lh * (lines.len() as f32 - 1.0) / 2.0;
                for (i, line) in lines.iter().enumerate() {
                    let p = view.to_screen(*cx, top + i as f32 * lh);
                    if !canvas.expand(200.0).contains(p) {
                        continue;
                    }
                    let font = FontId::proportional(px);
                    painter.text(p, Align2::CENTER_CENTER, line, font.clone(), c32(*color));
                    if *bold {
                        // egui's default font has no bold face: overdraw slightly offset.
                        painter.text(p + Vec2::new(0.45 * z.max(0.6), 0.0), Align2::CENTER_CENTER, line, font, c32(*color));
                    }
                }
            }
        }
    }

    // Selection outlines: the main selected topic slightly stronger.
    let sel_rounding = Rounding::same((app.omarchy.rounding.min(8)) as f32);
    for id in app.selection() {
        if let Some(n) = layout.node(&id) {
            let r = view.rect(&n.rect).expand(4.0);
            let w = if id == app.selected { 2.5_f32 } else { 2.0_f32 };
            painter.rect_stroke(r, sel_rounding, Stroke::new(w, accent));
        }
    }

    // Hover feedback + tooltip for clickable link badges.
    if app.topic_drag.is_none() {
        if let Some(p) = hover {
            if let Some(b) = badges.iter().find(|b| b.rect.expand(3.0).contains(p)) {
                painter.rect_stroke(b.rect.expand(1.5), Rounding::same(3.0), Stroke::new(1.8_f32, accent));
                let tip = link_tooltip(app, &b.link);
                let g = painter.layout_no_wrap(tip, FontId::proportional(12.0), ui.visuals().text_color());
                let at = Rect::from_center_size(
                    Pos2::new(b.rect.center().x, b.rect.top() - 8.0 - g.size().y / 2.0),
                    g.size(),
                );
                let v = ui.visuals();
                painter.rect(at.expand2(Vec2::new(5.0, 2.0)), v.window_rounding, v.window_fill, v.window_stroke);
                painter.galley(at.min, g, Color32::PLACEHOLDER);
            }
        }
    }

    // Fold buttons, on top of the branch lines.
    let bg = c32(sc.background);
    for f in folds.iter().filter(|f| f.visible) {
        let hot = hover.is_some_and(|p| p.distance(f.center) <= fold_r + 3.0) && app.topic_drag.is_none();
        if f.collapsed {
            // The scene already draws the hidden-count badge here; highlight it.
            if hot {
                painter.circle_stroke(f.center, fold_r + 2.0, Stroke::new(2.0_f32, accent));
            }
        } else {
            let fill = if hot { f.color } else { bg };
            let ink = if hot { bg } else { f.color };
            painter.circle(f.center, fold_r, fill, Stroke::new(1.5_f32, f.color));
            let h = fold_r * 0.5;
            painter.line_segment([f.center - Vec2::new(h, 0.0), f.center + Vec2::new(h, 0.0)], Stroke::new(1.8_f32, ink));
        }
        if hot {
            let tip = if f.collapsed { "Click to unfold" } else { "Click to fold" };
            let g = painter.layout_no_wrap(tip.to_string(), FontId::proportional(12.0), ui.visuals().text_color());
            let at = Rect::from_center_size(f.center - Vec2::new(0.0, fold_r + 6.0 + g.size().y / 2.0), g.size());
            let v = ui.visuals();
            painter.rect(at.expand2(Vec2::new(5.0, 2.0)), v.window_rounding, v.window_fill, v.window_stroke);
            painter.galley(at.min, g, Color32::PLACEHOLDER);
        }
    }

    if let Some(d) = &app.topic_drag {
        if let Some(n) = drop_target.as_ref().and_then(|t| layout.node(t)) {
            let r = view.rect(&n.rect).expand(6.0);
            painter.rect_stroke(r, sel_rounding, Stroke::new(3.0_f32, c32(app.omarchy.green)));
        }
        if let (Some(n), Some(t)) = (layout.node(&d.id), app.ed.topic(&d.id)) {
            let size = view.rect(&n.rect).size();
            let ghost = Rect::from_center_size(d.pos, size);
            painter.rect(ghost, sel_rounding, accent.gamma_multiply(0.25), Stroke::new(1.5_f32, accent));
            let extra = app.multi.len().saturating_sub(1);
            let label = if extra > 0 { format!("{} (+{extra})", t.title) } else { t.title.clone() };
            painter.text(d.pos, Align2::CENTER_CENTER, label, FontId::proportional(14.0 * z.max(0.7)), ui.visuals().text_color());
        }
    }

    if let Some(r) = marquee_rect {
        painter.rect(r, Rounding::ZERO, accent.gamma_multiply(0.12), Stroke::new(1.0_f32, accent));
    }

    // Hint for an empty-looking canvas.
    if app.ed.root().children.is_empty() && app.editing.is_none() {
        painter.text(
            canvas.center_bottom() - Vec2::new(0.0, 24.0),
            Align2::CENTER_BOTTOM,
            "Tab: add a subtopic   Enter: add a sibling   Click again or type: edit   Drag: move",
            FontId::proportional(13.0),
            Color32::from_gray(140),
        );
    }

    // Title editor, inside the bubble.
    if app.editing.as_ref().is_some_and(|e| e.area == Area::Map) {
        let id = app.editing.as_ref().unwrap().id.clone();
        match (layout.node(&id), app.ed.topic(&id)) {
            (Some(n), Some(t)) => {
                let th = theme::by_name(&app.ed.sheet().theme);
                let res = th.resolve(&t.style, n.depth, n.branch);
                let label_h = if t.labels.is_empty() { 0.0 } else { 18.0 };
                let cx = if t.has_link() { n.rect.cx() - LINK_BADGE_PAD * 0.45 } else { n.rect.cx() };
                let center = view.to_screen(cx, n.rect.y + (n.rect.h - label_h) / 2.0);
                let px = (res.font_size * z).max(9.0);
                let buf = &app.editing.as_ref().unwrap().buf;
                let (tw, th_) = EguiMeasure(&ctx).measure(if buf.is_empty() { " " } else { buf }, px, false);
                let place = Rect::from_center_size(center, Vec2::new((tw + px).max(24.0), th_));
                let look = EditLook::Bubble { text: c32(res.text) };
                title_editor(app, ui, Some(place), FontId::proportional(px), look);
            }
            _ => app.end_edit(&ctx, true),
        }
    }
}

fn fold_radius(zoom: f32) -> f32 {
    (9.0 * zoom).clamp(6.0, 14.0)
}

fn fold_buttons(app: &App, layout: &Layout, view: &View, hover: Option<Pos2>) -> Vec<Fold> {
    let sheet = app.ed.sheet();
    let th = theme::by_name(&sheet.theme);
    let kind = sheet.layout;
    let lines = theme::line_colors(&sheet.root);
    let r = fold_radius(view.zoom);
    layout
        .nodes
        .iter()
        .filter_map(|n| {
            let t = app.ed.topic(&n.id)?;
            if t.children.is_empty() {
                return None;
            }
            let collapsed = n.folded_children > 0;
            // The mind map's central topic has branches on both sides: no single
            // junction (fold it with Space or the menu instead).
            if n.side == Side::Center && kind == LayoutKind::MindMap && !collapsed {
                return None;
            }
            let (x, y) = junction(n, kind);
            let center = view.to_screen(x, y);
            let near = hover.is_some_and(|p| {
                view.rect(&n.rect).expand(30.0 * view.zoom.min(1.0)).contains(p) || p.distance(center) <= r + 10.0
            });
            let color = lines.get(&n.id).copied().unwrap_or(th.branches[n.branch % th.branches.len()]);
            Some(Fold {
                id: n.id.clone(),
                center,
                collapsed,
                visible: collapsed || near || app.is_selected(&n.id),
                color: c32(color),
            })
        })
        .collect()
}

fn zoom_about(app: &mut App, view: &View, anchor: Pos2, new_zoom: f32) {
    let new_zoom = new_zoom.clamp(MIN_ZOOM, MAX_ZOOM);
    let (mx, my) = view.to_map(anchor);
    app.cam.offset = anchor - view.center - Vec2::new(mx, my) * new_zoom;
    app.cam.zoom = new_zoom;
}

/// Zoom in/out around the canvas centre (menu and keyboard).
pub fn zoom_step(app: &mut App, factor: f32) {
    let z = (app.cam.zoom * factor).clamp(MIN_ZOOM, MAX_ZOOM);
    app.cam.offset *= z / app.cam.zoom;
    app.cam.zoom = z;
    app.auto_fit = false;
}

pub fn topic_menu(app: &mut App, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    let id = app.selected.clone();
    let is_root = id == app.ed.root().id;
    let many = app.multi.len();
    if many > 1 {
        ui.label(egui::RichText::new(format!("{many} topics selected")).weak());
    }
    if ui.button("Add subtopic\tTab").clicked() {
        crate::keys::add_child(app);
        ui.close_menu();
    }
    if ui.button("Add sibling\tEnter").clicked() {
        crate::keys::add_sibling(app);
        ui.close_menu();
    }
    if ui.add_enabled(!is_root, egui::Button::new("Add parent\tShift+Tab")).clicked() {
        if let Some(n) = app.ed.add_parent(&id, "Topic") {
            app.begin_edit(n, app.area, None);
        }
        ui.close_menu();
    }
    ui.separator();
    if ui.button("Edit title\tF2").clicked() {
        app.begin_edit(id.clone(), app.area, None);
        ui.close_menu();
    }
    if let Some(link) = app.ed.topic(&id).and_then(|t| t.effective_link()) {
        if ui.button("Open linked map / URL\tCtrl+Enter").clicked() {
            app.follow_link(&ctx, &link);
            ui.close_menu();
        }
    }
    if ui.button("Link to map or URL…\tCtrl+L").clicked() {
        app.vault.open_link_picker(id.clone());
        ui.close_menu();
    }
    let has_kids = app.selection().iter().any(|s| app.ed.topic(s).is_some_and(|t| !t.children.is_empty()));
    if ui.add_enabled(has_kids, egui::Button::new("Fold / unfold\tSpace")).clicked() {
        crate::keys::toggle_fold(app);
        ui.close_menu();
    }
    ui.separator();
    if ui.add_enabled(!is_root, egui::Button::new("Cut\tCtrl+X")).clicked() {
        crate::keys::cut(app, &ctx);
        ui.close_menu();
    }
    if ui.button("Copy\tCtrl+C").clicked() {
        crate::keys::copy(app, &ctx);
        ui.close_menu();
    }
    if ui.add_enabled(app.clipboard.is_some(), egui::Button::new("Paste as subtopic\tCtrl+V")).clicked() {
        crate::keys::paste(app);
        ui.close_menu();
    }
    ui.separator();
    let deletable = app.selection().iter().any(|s| *s != app.ed.root().id);
    let del = if many > 1 { format!("Delete {many} topics\tDel") } else { "Delete\tDel".to_string() };
    if ui.add_enabled(deletable, egui::Button::new(del)).clicked() {
        crate::keys::delete(app);
        ui.close_menu();
    }
}

/// How the title editor looks.
#[derive(Clone, Copy)]
pub enum EditLook {
    /// A normal text box (outline view).
    Box,
    /// No frame, centred, in the topic's own text colour: typing looks like
    /// editing the bubble itself.
    Bubble { text: Color32 },
}

/// The title text editor, used by both the canvas and the outline.
/// Enter commits, Shift+Enter adds a line, Escape cancels.
pub fn title_editor(app: &mut App, ui: &mut egui::Ui, place: Option<Rect>, font: FontId, look: EditLook) {
    let ctx = ui.ctx().clone();
    let te_id = egui::Id::new(TITLE_EDIT_ID);
    let shift_enter = ui.input(|i| i.key_pressed(Key::Enter) && i.modifiers.shift);
    let commit = !shift_enter && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
    let cancel = ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
    // Tab while editing (taken out of egui's input by the hook): commit,
    // then add a subtopic / indent as if not editing.
    let tab = app.edit_tab.take();

    let accent = app.accent();
    let Some(e) = app.editing.as_mut() else { return };
    let width = place.map(|r| r.width()).unwrap_or(ui.available_width());
    let mut te = egui::TextEdit::multiline(&mut e.buf).id(te_id).font(font).desired_rows(1).desired_width(width);
    let r = match look {
        EditLook::Box => match place {
            Some(rect) => ui.put(rect, te),
            None => ui.add(te),
        },
        EditLook::Bubble { text } => {
            te = te.frame(false).margin(Margin::ZERO).horizontal_align(Align::Center).text_color(text);
            ui.scope(|ui| {
                // Caret and selection that show up on the bubble's own colours.
                let v = ui.visuals_mut();
                v.text_cursor.stroke.color = text;
                v.selection.bg_fill = accent.gamma_multiply(0.35);
                v.selection.stroke.color = text;
                match place {
                    Some(rect) => ui.put(rect, te),
                    None => ui.add(te),
                }
            })
            .inner
        }
    };
    if e.first_frame {
        r.request_focus();
        if let Some(mut st) = egui::TextEdit::load_state(&ctx, te_id) {
            let n = e.buf.chars().count();
            let range = if e.select_all {
                CCursorRange::two(CCursor::new(0), CCursor::new(n))
            } else {
                CCursorRange::one(CCursor::new(n))
            };
            st.cursor.set_char_range(Some(range));
            st.store(&ctx, te_id);
        }
        e.first_frame = false;
    }
    let (id, buf) = (e.id.clone(), e.buf.clone());
    if r.changed() {
        app.ed.set_title(&id, &buf);
        // The bubble resizes on the next frame.
        ctx.request_repaint();
    }
    if cancel {
        app.end_edit(&ctx, false);
    } else if commit || tab.is_some() {
        app.end_edit(&ctx, true);
        if let Some(m) = tab {
            app.tabs.push(m);
            crate::keys::handle_tabs(app, &ctx);
        }
    } else if r.lost_focus() {
        app.end_edit(&ctx, true);
    }
}
