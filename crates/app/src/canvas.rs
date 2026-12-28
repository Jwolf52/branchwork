//! The map canvas: draws the scene, handles selection (click, Ctrl/Shift+click,
//! selection box), dragging topics, fold buttons, panning, zooming and
//! editing titles inside their bubbles.

use std::sync::Arc;

use bw_core::layout::{junction, layout_sheet, link_badge_rect, topic_fallback_link_badge, Layout, Measure, Side, LINK_BADGE_PAD};
use bw_core::model::{LayoutKind, TextAlign, TopicId};
use bw_core::scene::{self, Scene, Shape, LINE_HEIGHT};
use bw_core::theme;
use bw_core::vault::{self, LinkTarget};
use eframe::egui::{
    self, epaint::CubicBezierShape, text::CCursor, text::CCursorRange, Align, Align2, Color32, CursorIcon, FontId,
    Key, Margin, Modifiers, PointerButton, Pos2, Rect, Rounding, Sense, Stroke, Vec2,
};

use crate::tabs::RenderCacheKey;
use crate::{c32, omarchy, App, Area, FormatAction, TextTarget, TopicDrag, TITLE_EDIT_ID};

const MIN_ZOOM: f32 = 0.1;
const MAX_ZOOM: f32 = 4.0;

/// Quantizes zoomed canvas font sizes so smooth pinching/zooming doesn't grow
/// `epaint`'s `FontImplCache` and GPU `TextureAtlas` without bound.
pub fn quantize_font_size(px: f32) -> f32 {
    let clamped = px.clamp(3.0, 96.0);
    if clamped <= 24.0 {
        (clamped * 2.0).round() * 0.5
    } else {
        clamped.round()
    }
}

fn cached_layout_scene(app: &mut App, ctx: &egui::Context) -> (Arc<Layout>, Arc<Scene>) {
    let key = RenderCacheKey {
        rev: app.tab().ed.revision,
        view_rev: app.tab().ed.view_revision,
        active_sheet: app.tab().ed.active,
        theme_gen: app.theme_gen,
        ppp_bits: ctx.pixels_per_point().to_bits(),
    };
    if let Some((k, l, s)) = &app.tab().render_cache {
        if *k == key {
            return (Arc::clone(l), Arc::clone(s));
        }
    }
    let layout = Arc::new(layout_sheet(app.tab().ed.sheet(), &EguiMeasure(ctx)));
    let scene = Arc::new(scene::build(app.tab().ed.sheet(), &layout));
    app.tab_mut().render_cache = Some((key, Arc::clone(&layout), Arc::clone(&scene)));
    (layout, scene)
}

/// Measures titles with egui's own fonts so boxes fit what we draw.
pub struct EguiMeasure<'a>(pub &'a egui::Context);

impl Measure for EguiMeasure<'_> {
    fn measure(&self, text: &str, size: f32, bold: bool) -> (f32, f32) {
        let font = omarchy::font_id(size, bold, false, false);
        let g = self.0.fonts(|f| f.layout_no_wrap(text.to_string(), font, Color32::WHITE));
        let lines = text.split('\n').count().max(1) as f32;
        let w = g.size().x * if bold && !omarchy::has_bold_font() { 1.04 } else { 1.0 };
        (w + 2.0, (lines * size * LINE_HEIGHT).max(g.size().y))
    }

    fn measure_span(&self, text: &str, size: f32, bold: bool, italic: bool, code: bool) -> f32 {
        let font = omarchy::font_id(size, bold, italic, code);
        let g = self.0.fonts(|f| f.layout_no_wrap(text.to_string(), font, Color32::WHITE));
        g.size().x * if bold && !omarchy::has_bold_font() { 1.04 } else { 1.0 }
    }
}

fn layout_span_galley(
    painter: &egui::Painter,
    text: &str,
    font: FontId,
    color: Color32,
    faux_italic: bool,
) -> std::sync::Arc<egui::Galley> {
    if faux_italic {
        let mut job = egui::text::LayoutJob::default();
        job.append(
            text,
            0.0,
            egui::text::TextFormat {
                font_id: font,
                color,
                italics: true,
                ..Default::default()
            },
        );
        painter.layout_job(job)
    } else {
        painter.layout_no_wrap(text.to_string(), font, color)
    }
}

pub fn central(app: &mut App, ctx: &egui::Context) {
    let bg = c32(theme::by_name(&app.tab().ed.sheet().theme).background);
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
            let t = app.tab().ed.topic(&n.id)?;
            let link = topic_fallback_link_badge(t)?;
            let rect = view.rect(&link_badge_rect(n.rect, !t.labels.is_empty()));
            Some(LinkBadge { rect, link })
        })
        .collect()
}

/// Hit-tests rendered bold+underlined link spans inside `Shape::RichText` nodes
/// using the exact same quantized font sizes and alignment as drawing.
fn link_span_at(
    painter: &egui::Painter,
    sc: &Scene,
    view: &View,
    p: Pos2,
    editing_rect: Option<bw_core::layout::Rect>,
) -> Option<(Rect, String)> {
    let z = view.zoom;
    let has_bold = omarchy::has_bold_font();
    let has_italic = omarchy::has_italic_font();
    let has_bold_italic = omarchy::has_bold_italic_font();

    for shape in &sc.shapes[sc.topics_start..] {
        let Shape::RichText { rect, cy, lines, size, color, align, .. } = shape else { continue };
        if editing_rect.is_some_and(|r| r.intersects(rect) || r.contains(rect.cx(), rect.cy())) {
            continue;
        }
        let screen_rect = view.rect(rect);
        if !screen_rect.expand(4.0).contains(p) {
            continue;
        }
        if !lines.iter().any(|l| l.spans.iter().any(|sp| sp.style.is_link && !sp.text.trim().is_empty())) {
            continue;
        }
        let px = quantize_font_size(*size * z);
        if px < 3.0 {
            continue;
        }
        let lh = size * LINE_HEIGHT;
        let top = cy - lh * (lines.len().max(1) as f32 - 1.0) / 2.0;
        let text_col = c32(*color);

        for (i, line) in lines.iter().enumerate() {
            if line.spans.is_empty() {
                continue;
            }
            let line_cy = view.to_screen(rect.cx(), top + i as f32 * lh).y;
            let mut laid_out = Vec::with_capacity(line.spans.len());
            let mut line_w = 0.0_f32;
            for span in &line.spans {
                let st = span.style;
                let font = omarchy::font_id(px, st.bold, st.italic, st.code);
                let faux_italic = st.italic
                    && !st.code
                    && if st.bold {
                        !has_bold_italic && (has_bold || !has_italic)
                    } else {
                        !has_italic
                    };
                let galley = layout_span_galley(painter, &span.text, font, text_col, faux_italic);
                line_w += galley.size().x;
                laid_out.push((galley, span));
            }
            let mut x = match align {
                TextAlign::Left => screen_rect.left(),
                TextAlign::Center => screen_rect.center().x - line_w / 2.0,
                TextAlign::Right => screen_rect.right() - line_w,
            };
            for (galley, span) in laid_out {
                let gsize = galley.size();
                let span_rect = Rect::from_min_size(Pos2::new(x, line_cy - gsize.y / 2.0), gsize);
                if span.style.is_link && !span.text.trim().is_empty() && span_rect.expand(1.5).contains(p) {
                    if let Some(target) = &span.link_target {
                        return Some((span_rect, target.clone()));
                    }
                }
                x += gsize.x;
            }
        }
    }
    None
}

pub fn link_tooltip(app: &App, raw: &str) -> String {
    match vault::resolve_link(raw, app.tab().path.as_deref(), app.vault.root(), &app.vault.files) {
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
    let tab = app.tab_mut();
    tab.cam.zoom = zoom;
    tab.cam.offset = -Vec2::new(b.cx(), b.cy()) * zoom;
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    let (mut layout, mut sc) = cached_layout_scene(app, &ctx);
    let (canvas, resp) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());

    // Fit on request, and keep fitting while the window settles or is resized
    // until the user pans or zooms.
    if app.tab().fit_pending || (app.tab().auto_fit && canvas.size() != app.last_canvas) {
        fit(app, &layout, canvas);
        let tab = app.tab_mut();
        tab.fit_pending = false;
        tab.auto_fit = true;
    }
    app.last_canvas = canvas.size();

    // ---- input -----------------------------------------------------------
    let view = View { center: canvas.center(), offset: app.tab().cam.offset, zoom: app.tab().cam.zoom };
    let hit_at = |p: Pos2| {
        let (x, y) = view.to_map(p);
        layout.hit(x, y).map(|n| n.id.clone())
    };
    let root_id = app.tab().ed.root().id.clone();
    let mods = ctx.input(|i| i.modifiers);
    let hover = ctx.input(|i| i.pointer.hover_pos()).filter(|p| canvas.contains(*p));
    let editing_rect_input = app
        .editing
        .as_ref()
        .filter(|e| e.area == Area::Map)
        .and_then(|e| layout.node(&e.id).map(|n| n.rect));

    let folds = fold_buttons(app, &layout, &view, hover);
    let fold_r = fold_radius(view.zoom);
    let fold_at = |p: Pos2| folds.iter().find(|f| f.visible && p.distance(f.center) <= fold_r + 3.0).map(|f| f.id.clone());
    let badges = link_badges(app, &layout, &view);
    let badge_at = |p: Pos2| badges.iter().find(|b| b.rect.expand(3.0).contains(p)).map(|b| b.link.clone());
    let painter = ui.painter_at(canvas);

    let mut did_edit = false;
    let prev_rev = app.tab().ed.render_revision();
    let prev_sheet = app.tab().ed.active;

    if resp.clicked() || resp.secondary_clicked() || resp.double_clicked() {
        app.tab_mut().area = Area::Map;
        let p = resp.interact_pointer_pos();
        let fold = p.and_then(fold_at);
        let badge_link = if resp.clicked() { p.and_then(badge_at) } else { None };
        let span_link = if resp.clicked() && !mods.command && !mods.shift && badge_link.is_none() && fold.is_none() {
            p.and_then(|pos| link_span_at(&painter, &sc, &view, pos, editing_rect_input)).map(|(_, t)| t)
        } else {
            None
        };
        if let Some(id) = fold {
            if resp.clicked() {
                app.end_edit(&ctx, true);
                app.toggle_collapsed(&id);
                did_edit = true;
                // Don't leave the selection on topics that just got hidden.
                let hidden = |s: &TopicId| *s != id && app.tab().ed.topic(&id).is_some_and(|t| t.collapsed && t.contains(s));
                if app.selection().iter().any(hidden) {
                    app.select(id);
                    app.tab_mut().reveal_map = false;
                }
            }
        } else if let Some(link) = badge_link.or(span_link) {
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
                        let only_this = app.tab().selected == id && app.tab().multi.is_empty();
                        app.select(id.clone());
                        if resp.double_clicked() {
                            app.begin_edit(id, Area::Map, None);
                        } else if resp.clicked() && only_this && app.editing.is_none() {
                            // Clicking the selected topic again edits it in place.
                            let title = app.tab().ed.topic(&id).map(|t| t.title.clone()).unwrap_or_default();
                            app.begin_edit(id, Area::Map, Some(title));
                        }
                    }
                    app.tab_mut().reveal_map = false;
                }
                None => {
                    app.end_edit(&ctx, true);
                    app.last_text_target = TextTarget::None;
                    if resp.clicked() && !mods.command && !mods.shift {
                        app.tab_mut().multi.clear();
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
        let tab = app.tab_mut();
        tab.cam.offset += resp.drag_delta();
        tab.auto_fit = false;
        ctx.set_cursor_icon(CursorIcon::Grabbing);
    }

    // Drop target: reorder within the same branch (between siblings or on a
    // sibling's leading/trailing edge), or reparent onto another bubble.
    let drop_target = app.topic_drag.as_ref().and_then(|d| {
        canvas_drop_target(app, &layout, &view, d, hit_at(d.pos))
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
                app.tab_mut().area = Area::Map;
            } else if !add {
                app.tab_mut().multi.clear();
            }
            app.marquee = None;
            marquee_rect = None;
        }
    }

    if resp.drag_stopped() {
        app.pan_drag = false;
        if let Some(d) = app.topic_drag.take() {
            if let Some(drop) = drop_target.as_ref() {
                let action = match drop {
                    CanvasDrop::Reorder { parent, index, .. } => {
                        crate::DropAction::Reorder { parent: parent.clone(), index: *index }
                    }
                    CanvasDrop::Reparent { target } => crate::DropAction::Reparent { target: target.clone() },
                };
                if app.apply_topic_drop(&ctx, &d.id, action) {
                    did_edit = true;
                }
            }
        }
    }

    if resp.hovered() {
        let (zoom_delta, scroll, pointer) = ctx.input(|i| (i.zoom_delta(), i.smooth_scroll_delta, i.pointer.hover_pos()));
        if zoom_delta != 1.0 {
            let anchor = pointer.unwrap_or(canvas.center());
            let new_zoom = app.tab().cam.zoom * zoom_delta;
            zoom_about(app, &view, anchor, new_zoom);
            app.tab_mut().auto_fit = false;
        } else if scroll != Vec2::ZERO {
            let tab = app.tab_mut();
            tab.cam.offset += scroll;
            tab.auto_fit = false;
        }
        if app.topic_drag.is_none()
            && (hover.and_then(fold_at).is_some()
                || hover.and_then(badge_at).is_some()
                || hover.and_then(|pos| link_span_at(&painter, &sc, &view, pos, editing_rect_input)).is_some())
        {
            ctx.set_cursor_icon(CursorIcon::PointingHand);
        }
    }

    resp.context_menu(|ui| topic_menu(app, ui));

    // Refresh cached layout/scene once if input modified the document or switched sheets.
    if did_edit || app.tab().ed.render_revision() != prev_rev || app.tab().ed.active != prev_sheet {
        let pair = cached_layout_scene(app, &ctx);
        layout = pair.0;
        sc = pair.1;
    }

    // ---- draw ------------------------------------------------------------
    if app.tab().ed.revision != app.tab().map_rev {
        let tab = app.tab_mut();
        tab.map_rev = tab.ed.revision;
        tab.reveal_map = true;
    }
    if app.tab().reveal_map {
        if let Some(n) = layout.node(&app.tab().selected) {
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
            app.tab_mut().cam.offset += d;
        }
        app.tab_mut().reveal_map = false;
    }
    let view = View { center: canvas.center(), offset: app.tab().cam.offset, zoom: app.tab().cam.zoom };
    // Positions may have moved with the camera.
    let folds = fold_buttons(app, &layout, &view, hover);
    let badges = link_badges(app, &layout, &view);
    let accent = app.accent();

    // The title being edited is drawn by the text editor, not the scene.
    let editing_map = app.editing.as_ref().filter(|e| e.area == Area::Map).and_then(|e| {
        let n = layout.node(&e.id)?;
        Some((n.rect, app.tab().ed.topic(&e.id)?.title.clone()))
    });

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
            Shape::Text { cx, cy, lines, size, color, bold, italic } => {
                if let Some((r, title)) = &editing_map {
                    if r.contains(*cx, *cy) && lines.join("\n") == *title {
                        continue;
                    }
                }
                let px = quantize_font_size(size * z);
                if size * z < 3.0 {
                    continue;
                }
                let lh = size * LINE_HEIGHT;
                let top = cy - lh * (lines.len() as f32 - 1.0) / 2.0;
                let text_col = c32(*color);
                let faux_bold = *bold && !omarchy::has_bold_font();
                let faux_italic = *italic
                    && if *bold {
                        !omarchy::has_bold_italic_font() && (omarchy::has_bold_font() || !omarchy::has_italic_font())
                    } else {
                        !omarchy::has_italic_font()
                    };
                for (i, line) in lines.iter().enumerate() {
                    let p = view.to_screen(*cx, top + i as f32 * lh);
                    if !canvas.expand(200.0).contains(p) {
                        continue;
                    }
                    let font = omarchy::font_id(px, *bold, *italic, false);
                    let galley = layout_span_galley(&painter, line, font, text_col, faux_italic);
                    let pos = p - galley.size() / 2.0;
                    painter.galley(pos, galley.clone(), text_col);
                    if faux_bold {
                        painter.galley(pos + Vec2::new(0.45 * z.max(0.6), 0.0), galley, text_col);
                    }
                }
            }
            Shape::RichText { rect, cx: _, cy, lines, size, color, align } => {
                if let Some((r, _)) = &editing_map {
                    if r.intersects(rect) || r.contains(rect.cx(), rect.cy()) {
                        continue;
                    }
                }
                let px = quantize_font_size(size * z);
                if size * z < 3.0 {
                    continue;
                }
                let screen_rect = view.rect(rect);
                if !screen_rect.expand(200.0).intersects(canvas) {
                    continue;
                }
                let lh = size * LINE_HEIGHT;
                let top = cy - lh * (lines.len().max(1) as f32 - 1.0) / 2.0;
                // Keep topic ink color for links so Obsidian-style bold + underlined
                // links stay readable across every bubble fill and theme.
                let text_col = c32(*color);
                let code_bg = text_col.gamma_multiply(0.14);
                let hl_bg = Color32::from_rgba_unmultiplied(255, 224, 102, 110);
                let bg_rounding = Rounding::same(3.0 * z);
                let pad = Vec2::new(1.5 * z, 0.5 * z);
                let has_bold = omarchy::has_bold_font();
                let has_italic = omarchy::has_italic_font();
                let has_bold_italic = omarchy::has_bold_italic_font();
                for (i, line) in lines.iter().enumerate() {
                    let line_cy = view.to_screen(rect.cx(), top + i as f32 * lh).y;
                    if line_cy < canvas.top() - 200.0 || line_cy > canvas.bottom() + 200.0 || line.spans.is_empty() {
                        continue;
                    }
                    let mut laid_out = Vec::with_capacity(line.spans.len());
                    let mut line_w = 0.0_f32;
                    for span in &line.spans {
                        let st = span.style;
                        let font = omarchy::font_id(px, st.bold, st.italic, st.code);
                        let faux_italic = st.italic
                            && !st.code
                            && if st.bold {
                                !has_bold_italic && (has_bold || !has_italic)
                            } else {
                                !has_italic
                            };
                        let faux_bold = st.bold && !has_bold;
                        let galley = layout_span_galley(&painter, &span.text, font, text_col, faux_italic);
                        line_w += galley.size().x;
                        laid_out.push((galley, st, faux_bold));
                    }
                    let mut x = match align {
                        TextAlign::Left => screen_rect.left(),
                        TextAlign::Center => screen_rect.center().x - line_w / 2.0,
                        TextAlign::Right => screen_rect.right() - line_w,
                    };
                    for (galley, st, faux_bold) in laid_out {
                        let gsize = galley.size();
                        let span_rect = Rect::from_min_size(Pos2::new(x, line_cy - gsize.y / 2.0), gsize);
                        if st.highlight {
                            painter.rect_filled(span_rect.expand2(pad), bg_rounding, hl_bg);
                        }
                        if st.code {
                            painter.rect_filled(span_rect.expand2(pad), bg_rounding, code_bg);
                        }
                        painter.galley(span_rect.min, galley.clone(), text_col);
                        if faux_bold {
                            painter.galley(span_rect.min + Vec2::new(0.45 * z.max(0.6), 0.0), galley, text_col);
                        }
                        if st.underline || st.is_link {
                            let uw = if st.is_link { (1.3 * z).max(1.0) } else { (1.0 * z).max(0.8) };
                            let uy = span_rect.bottom() - (0.8 * z).max(0.5);
                            painter.line_segment(
                                [Pos2::new(span_rect.left(), uy), Pos2::new(span_rect.right(), uy)],
                                Stroke::new(uw, text_col),
                            );
                        }
                        if st.strikethrough {
                            let sw = (1.0 * z).max(0.8);
                            let sy = span_rect.center().y;
                            painter.line_segment(
                                [Pos2::new(span_rect.left(), sy), Pos2::new(span_rect.right(), sy)],
                                Stroke::new(sw, text_col),
                            );
                        }
                        x += gsize.x;
                    }
                }
            }
        }
    }

    // Selection outlines: the main selected topic slightly stronger.
    let sel_rounding = Rounding::same((8.0 * z + 2.0).clamp(4.0, 14.0));
    for id in app.selection() {
        if let Some(n) = layout.node(&id) {
            let r = view.rect(&n.rect).expand(4.0);
            let w = if id == app.tab().selected { 2.5_f32 } else { 2.0_f32 };
            painter.rect_stroke(r, sel_rounding, Stroke::new(w, accent));
        }
    }

    // Hover feedback + tooltip for clickable fallback link badges and inline link spans.
    if app.topic_drag.is_none() {
        if let Some(p) = hover {
            let draw_tip = |anchor_rect: Rect, link: &str| {
                let tip = link_tooltip(app, link);
                let g = painter.layout_no_wrap(tip, FontId::proportional(omarchy::UI_FONT_SMALL), ui.visuals().text_color());
                let at = Rect::from_center_size(
                    Pos2::new(anchor_rect.center().x, anchor_rect.top() - 8.0 - g.size().y / 2.0),
                    g.size(),
                );
                let v = ui.visuals();
                painter.rect(at.expand2(Vec2::new(5.0, 2.0)), v.window_rounding, v.window_fill, v.window_stroke);
                painter.galley(at.min, g, Color32::PLACEHOLDER);
            };
            if let Some(b) = badges.iter().find(|b| b.rect.expand(3.0).contains(p)) {
                painter.rect_stroke(b.rect.expand(1.5), Rounding::same(4.0), Stroke::new(1.8_f32, accent));
                draw_tip(b.rect, &b.link);
            } else if let Some((span_rect, target)) =
                link_span_at(&painter, &sc, &view, p, editing_map.as_ref().map(|(r, _)| *r))
            {
                painter.rect_filled(span_rect.expand2(Vec2::new(2.0, 1.0)), Rounding::same(3.0), accent.gamma_multiply(0.18));
                let uy = span_rect.bottom() - (0.8 * z).max(0.5);
                painter.line_segment(
                    [Pos2::new(span_rect.left(), uy), Pos2::new(span_rect.right(), uy)],
                    Stroke::new((1.6 * z).max(1.2), accent),
                );
                draw_tip(span_rect, &target);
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
        match &drop_target {
            Some(CanvasDrop::Reparent { target }) => {
                if let Some(n) = layout.node(target) {
                    let r = view.rect(&n.rect).expand(6.0);
                    painter.rect_stroke(r, sel_rounding, Stroke::new(3.0_f32, c32(app.omarchy.green)));
                }
            }
            Some(CanvasDrop::Reorder { line, .. }) => {
                let stroke = Stroke::new(3.0_f32, accent);
                painter.line_segment(*line, stroke);
                painter.circle_filled(line[0], 4.0, accent);
                painter.circle_filled(line[1], 4.0, accent);
            }
            None => {}
        }
        if let (Some(n), Some(t)) = (layout.node(&d.id), app.tab().ed.topic(&d.id)) {
            let size = view.rect(&n.rect).size();
            let ghost = Rect::from_center_size(d.pos, size);
            painter.rect(ghost, sel_rounding, accent.gamma_multiply(0.25), Stroke::new(1.5_f32, accent));
            let extra = app.tab().multi.len().saturating_sub(1);
            let label = if extra > 0 { format!("{} (+{extra})", t.title) } else { t.title.clone() };
            painter.text(d.pos, Align2::CENTER_CENTER, label, FontId::proportional(14.0 * z.max(0.7)), ui.visuals().text_color());
        }
    }

    if let Some(r) = marquee_rect {
        painter.rect(r, Rounding::same(4.0), accent.gamma_multiply(0.12), Stroke::new(1.0_f32, accent));
    }

    // Hint for an empty-looking canvas.
    if app.tab().ed.root().children.is_empty() && app.editing.is_none() {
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
        match (layout.node(&id), app.tab().ed.topic(&id)) {
            (Some(n), Some(t)) => {
                let sheet = app.tab().ed.sheet();
                let th = theme::by_name(&sheet.theme);
                let lines = theme::line_colors(&sheet.root);
                let res = th.resolve(&theme::effective_style(t, &lines), n.depth, n.branch);
                let label_h = if t.labels.is_empty() { 0.0 } else { 18.0 };
                let has_badge = topic_fallback_link_badge(t).is_some();
                let link_w = if has_badge { LINK_BADGE_PAD } else { 0.0 };
                let cx = if has_badge { n.rect.cx() - LINK_BADGE_PAD * 0.45 } else { n.rect.cx() };
                let center = view.to_screen(cx, n.rect.y + (n.rect.h - label_h) / 2.0);
                let px = quantize_font_size((res.font_size * z).max(9.0));
                let font = omarchy::font_id(px, res.bold, res.italic, false);
                let max_w_map = t.style.max_width.unwrap_or_else(|| bw_core::richtext::default_max_width(n.depth));
                let wrap_w = (max_w_map * z).min((canvas.width() - 32.0).max(80.0)).max(px * 4.0);
                let buf = app.editing.as_ref().unwrap().buf.clone();
                let text_col = c32(res.text);
                // Trailing space forces layout of a final empty line after `\n` and avoids clipping the caret.
                let measure_str = if buf.is_empty() { " ".to_string() } else { format!("{buf} ") };
                let job = egui::text::LayoutJob::simple(measure_str, font.clone(), text_col, wrap_w);
                let g = ctx.fonts(|f| f.layout_job(job));
                let base_pad = match n.depth {
                    0 => 26.0,
                    1 => 18.0,
                    _ => 12.0,
                };
                let inner_w = ((n.rect.w - 2.0 * base_pad - link_w) * z).max(0.0);
                let editor_w = (g.size().x + 8.0).max(inner_w).max(px * 2.0).min(wrap_w + 8.0);
                let editor_h = g.size().y.max(px * LINE_HEIGHT) + 4.0;
                let place = Rect::from_center_size(center, Vec2::new(editor_w, editor_h));
                let look = EditLook::Bubble { text: text_col, align: res.text_align };
                title_editor(app, ui, Some(place), font, look);
            }
            _ => app.end_edit(&ctx, true),
        }
    }
}

enum CanvasDrop {
    /// Insert before `index` in `parent`'s children, showing an indicator line.
    Reorder { parent: TopicId, index: usize, line: [Pos2; 2] },
    /// Nest as a child of `target`.
    Reparent { target: TopicId },
}

fn siblings_horizontal(kind: LayoutKind, depth: usize) -> bool {
    matches!((kind, depth), (LayoutKind::Tree, _) | (LayoutKind::TimelineAcross, 1))
}

fn edge_line(rect: Rect, horizontal: bool, before: bool) -> [Pos2; 2] {
    let pad = 4.0_f32;
    if horizontal {
        let x = if before { rect.left() - pad } else { rect.right() + pad };
        [Pos2::new(x, rect.top()), Pos2::new(x, rect.bottom())]
    } else {
        let y = if before { rect.top() - pad } else { rect.bottom() + pad };
        [Pos2::new(rect.left(), y), Pos2::new(rect.right(), y)]
    }
}

/// Resolves a canvas bubble drag to either a same-branch reorder insertion
/// slot or a reparent target.
fn canvas_drop_target(
    app: &App,
    layout: &Layout,
    view: &View,
    drag: &TopicDrag,
    hit: Option<TopicId>,
) -> Option<CanvasDrop> {
    let root = app.tab().ed.root();
    let kind = app.tab().ed.sheet().layout;
    let (drag_parent, _) = root.parent_of(&drag.id)?;
    let dragged_topic = app.tab().ed.topic(&drag.id)?;

    // 1. Pointer is directly over another bubble.
    if let Some(target_id) = hit {
        if dragged_topic.contains(&target_id) || app.is_selected(&target_id) {
            return None;
        }
        if let (Some((t_parent, t_idx)), Some(tn)) = (root.parent_of(&target_id), layout.node(&target_id)) {
            if t_parent == drag_parent {
                let r = view.rect(&tn.rect);
                let horizontal = siblings_horizontal(kind, tn.depth);
                let reversed = kind == LayoutKind::TimelineAcross && tn.depth == 2 && tn.side == Side::Up;
                let frac = if horizontal {
                    ((drag.pos.x - r.left()) / r.width().max(1.0)).clamp(0.0, 1.0)
                } else {
                    ((drag.pos.y - r.top()) / r.height().max(1.0)).clamp(0.0, 1.0)
                };
                if frac < 0.30 {
                    let index = if reversed { t_idx + 1 } else { t_idx };
                    if app.reorder_is_noop(&drag.id, &drag_parent, index) {
                        return None;
                    }
                    return Some(CanvasDrop::Reorder {
                        parent: drag_parent,
                        index,
                        line: edge_line(r, horizontal, true),
                    });
                } else if frac > 0.70 {
                    let index = if reversed { t_idx } else { t_idx + 1 };
                    if app.reorder_is_noop(&drag.id, &drag_parent, index) {
                        return None;
                    }
                    return Some(CanvasDrop::Reorder {
                        parent: drag_parent,
                        index,
                        line: edge_line(r, horizontal, false),
                    });
                }
            }
        }
        return Some(CanvasDrop::Reparent { target: target_id });
    }

    // 2. Pointer is in the gap between or just past siblings in the same branch.
    let parent_topic = root.find(&drag_parent)?;
    let drag_node = layout.node(&drag.id)?;
    let horizontal = siblings_horizontal(kind, drag_node.depth);
    let reversed = kind == LayoutKind::TimelineAcross && drag_node.depth == 2 && drag_node.side == Side::Up;
    let z = view.zoom;
    let cross_pad = 64.0 * z.max(0.5);
    let end_pad = 48.0 * z.max(0.5);

    // Collect visible siblings; for MindMap depth 1, group by left/right side.
    let mut group: Vec<(usize, Rect)> = parent_topic
        .children
        .iter()
        .enumerate()
        .filter_map(|(i, c)| {
            let n = layout.node(&c.id)?;
            Some((i, view.rect(&n.rect), n.side))
        })
        .filter(|(_, _, side)| {
            if kind == LayoutKind::MindMap && drag_node.depth == 1 {
                let want_right = drag.pos.x >= view.center.x + view.offset.x;
                if want_right { *side == Side::Right } else { *side == Side::Left }
            } else {
                true
            }
        })
        .map(|(i, r, _)| (i, r))
        .collect();

    if group.is_empty() {
        return None;
    }

    type RectEdge = fn(&Rect) -> f32;
    let (main_start, main_end, cross_start, cross_end): (RectEdge, RectEdge, RectEdge, RectEdge) = if horizontal {
        (Rect::left, Rect::right, Rect::top, Rect::bottom)
    } else {
        (Rect::top, Rect::bottom, Rect::left, Rect::right)
    };
    let (drag_main, drag_cross) = if horizontal { (drag.pos.x, drag.pos.y) } else { (drag.pos.y, drag.pos.x) };

    group.sort_by(|a, b| {
        ((main_start(&a.1) + main_end(&a.1)) * 0.5).total_cmp(&((main_start(&b.1) + main_end(&b.1)) * 0.5))
    });
    let (cross_min, cross_max) = group.iter().fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), (_, r)| {
        (lo.min(cross_start(r)), hi.max(cross_end(r)))
    });
    if drag_cross < cross_min - cross_pad || drag_cross > cross_max + cross_pad {
        return None;
    }
    let first = group.first()?;
    let last = group.last()?;
    if drag_main < main_start(&first.1) - end_pad || drag_main > main_end(&last.1) + end_pad {
        return None;
    }
    let first_center = (main_start(&first.1) + main_end(&first.1)) * 0.5;
    let last_center = (main_start(&last.1) + main_end(&last.1)) * 0.5;
    let (index, line_main) = if drag_main < first_center {
        let idx = if reversed { first.0 + 1 } else { first.0 };
        (idx, main_start(&first.1) - 6.0)
    } else if drag_main > last_center {
        let idx = if reversed { last.0 } else { last.0 + 1 };
        (idx, main_end(&last.1) + 6.0)
    } else {
        let pos = group
            .windows(2)
            .position(|w| drag_main <= (main_start(&w[1].1) + main_end(&w[1].1)) * 0.5)?;
        let mid = (main_end(&group[pos].1) + main_start(&group[pos + 1].1)) * 0.5;
        let idx = if reversed { group[pos + 1].0 + 1 } else { group[pos + 1].0 };
        (idx, mid)
    };
    if app.reorder_is_noop(&drag.id, &drag_parent, index) {
        return None;
    }
    let line = if horizontal {
        [Pos2::new(line_main, cross_min), Pos2::new(line_main, cross_max)]
    } else {
        [Pos2::new(cross_min, line_main), Pos2::new(cross_max, line_main)]
    };
    Some(CanvasDrop::Reorder { parent: drag_parent, index, line })
}

fn fold_radius(zoom: f32) -> f32 {
    (9.0 * zoom).clamp(6.0, 14.0)
}

fn fold_buttons(app: &App, layout: &Layout, view: &View, hover: Option<Pos2>) -> Vec<Fold> {
    let sheet = app.tab().ed.sheet();
    let th = theme::by_name(&sheet.theme);
    let kind = sheet.layout;
    let lines = theme::line_colors(&sheet.root);
    let r = fold_radius(view.zoom);
    layout
        .nodes
        .iter()
        .filter_map(|n| {
            let t = app.tab().ed.topic(&n.id)?;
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
    let tab = app.tab_mut();
    tab.cam.offset = anchor - view.center - Vec2::new(mx, my) * new_zoom;
    tab.cam.zoom = new_zoom;
}

/// Zoom in/out around the canvas centre (menu and keyboard).
pub fn zoom_step(app: &mut App, factor: f32) {
    let tab = app.tab_mut();
    let z = (tab.cam.zoom * factor).clamp(MIN_ZOOM, MAX_ZOOM);
    tab.cam.offset *= z / tab.cam.zoom;
    tab.cam.zoom = z;
    tab.auto_fit = false;
}

pub fn topic_menu(app: &mut App, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    let id = app.tab().selected.clone();
    let is_root = id == app.tab().ed.root().id;
    let many = app.tab().multi.len();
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
        let area = app.tab().area;
        if let Some(n) = app.tab_mut().ed.add_parent(&id, "Topic") {
            app.begin_edit(n, area, None);
        }
        ui.close_menu();
    }
    ui.separator();
    if ui.button("Edit title\tF2").clicked() {
        let area = app.tab().area;
        app.begin_edit(id.clone(), area, None);
        ui.close_menu();
    }
    if let Some(link) = app.tab().ed.topic(&id).and_then(|t| t.effective_link()) {
        if ui.button("Open linked map / URL\tCtrl+Enter").clicked() {
            app.follow_link(&ctx, &link);
            ui.close_menu();
        }
    }
    if ui.button("Link to map or URL…\tCtrl+L").clicked() {
        app.vault.toggle_link_picker(id.clone());
        ui.close_menu();
    }
    let has_kids = app.selection().iter().any(|s| app.tab().ed.topic(s).is_some_and(|t| !t.children.is_empty()));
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
    let deletable = app.selection().iter().any(|s| *s != app.tab().ed.root().id);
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
    /// No frame, aligned like the topic, in the topic's own text colour: typing
    /// looks like editing the bubble itself.
    Bubble { text: Color32, align: TextAlign },
}

/// The title text editor, used by both the canvas and the outline.
/// Enter commits, Shift+Enter adds a line, Escape cancels.
pub fn title_editor(app: &mut App, ui: &mut egui::Ui, place: Option<Rect>, font: FontId, look: EditLook) {
    let ctx = ui.ctx().clone();
    let te_id = egui::Id::new(TITLE_EDIT_ID);
    app.last_text_target = TextTarget::Title;

    // Formatting shortcuts inside the inline title editor (consume CMD_SHIFT before COMMAND).
    const CMD_SHIFT: Modifiers = Modifiers { shift: true, ..Modifiers::COMMAND };
    let fmt_action = ui.input_mut(|i| {
        if i.consume_key(CMD_SHIFT, Key::X) {
            Some(FormatAction::Strikethrough)
        } else if i.consume_key(CMD_SHIFT, Key::H) {
            Some(FormatAction::Highlight)
        } else if i.consume_key(Modifiers::COMMAND, Key::B) {
            Some(FormatAction::Bold)
        } else if i.consume_key(Modifiers::COMMAND, Key::I) {
            Some(FormatAction::Italic)
        } else if i.consume_key(Modifiers::COMMAND, Key::U) {
            Some(FormatAction::Underline)
        } else if i.consume_key(Modifiers::COMMAND, Key::Backtick) {
            Some(FormatAction::Code)
        } else {
            None
        }
    });
    if let Some(action) = fmt_action {
        if let Some(st) = egui::TextEdit::load_state(&ctx, te_id) {
            if let Some(range) = st.cursor.char_range() {
                let s = range.primary.index.min(range.secondary.index);
                let end = range.primary.index.max(range.secondary.index);
                app.last_edit_cursor = Some((s, end));
            }
        }
        app.apply_format_action(&ctx, action);
    }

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
        EditLook::Bubble { text, align } => {
            let h_align = match align {
                TextAlign::Left => Align::LEFT,
                TextAlign::Center => Align::Center,
                TextAlign::Right => Align::RIGHT,
            };
            te = te.frame(false).margin(Margin::ZERO).horizontal_align(h_align).text_color(text);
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
    let mut refocused = false;
    let mut updated_cursor = None;
    if let Some((s, end)) = e.refocus_cursor.take() {
        r.request_focus();
        if let Some(mut st) = egui::TextEdit::load_state(&ctx, te_id) {
            let max_c = e.buf.chars().count();
            let cs = s.min(max_c);
            let ce = end.min(max_c);
            st.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(cs), CCursor::new(ce))));
            st.store(&ctx, te_id);
        }
        updated_cursor = Some((s, end));
        e.first_frame = false;
        refocused = true;
    } else if e.first_frame {
        r.request_focus();
        if let Some(mut st) = egui::TextEdit::load_state(&ctx, te_id) {
            let n = e.buf.chars().count();
            let (range, cur) = if e.select_all {
                (CCursorRange::two(CCursor::new(0), CCursor::new(n)), (0, n))
            } else {
                (CCursorRange::one(CCursor::new(n)), (n, n))
            };
            st.cursor.set_char_range(Some(range));
            st.store(&ctx, te_id);
            updated_cursor = Some(cur);
        }
        e.first_frame = false;
        refocused = true;
    }
    let (id, buf) = (e.id.clone(), e.buf.clone());
    if !refocused {
        if let Some(st) = egui::TextEdit::load_state(&ctx, te_id) {
            if let Some(range) = st.cursor.char_range() {
                let s = range.primary.index.min(range.secondary.index);
                let end = range.primary.index.max(range.secondary.index);
                updated_cursor = Some((s, end));
            }
        }
    }
    if let Some(cur) = updated_cursor {
        app.last_edit_cursor = Some(cur);
    }
    if r.changed() {
        app.tab_mut().ed.set_title(&id, &buf);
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
    } else if r.lost_focus() && !refocused {
        app.end_edit(&ctx, true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn quantize_font_size_bounds_distinct_sizes() {
        let mut sizes: HashSet<u32> = HashSet::new();
        for i in 0..1000 {
            let z = 0.1 + (i as f32 / 1000.0) * 3.9;
            let q = quantize_font_size(14.0 * z);
            assert!((3.0..=96.0).contains(&q));
            sizes.insert((q * 10.0).round() as u32);
        }
        assert!(sizes.len() <= 80, "expected bounded quantized font count, got {}", sizes.len());
    }
}
