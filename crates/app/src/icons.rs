//! Crisp vector UI icons drawn with `egui::Painter` so controls never depend
//! on Unicode symbol coverage in system fonts (avoiding tofu boxes `▯`).

use eframe::egui::{self, pos2, Color32, FontId, Painter, Pos2, Rect, Rounding, Sense, Stroke, Vec2};

/// Right-pointing `>` chevron (closed folder, collapsed outline node).
pub fn paint_chevron_right(painter: &Painter, center: Pos2, size: f32, color: Color32) {
    let dx = size * 0.24;
    let dy = size * 0.42;
    let stroke = Stroke::new(1.5_f32, color);
    let pts = vec![
        pos2(center.x - dx, center.y - dy),
        pos2(center.x + dx, center.y),
        pos2(center.x - dx, center.y + dy),
    ];
    painter.add(egui::Shape::line(pts, stroke));
}

/// Down-pointing `v` chevron (open folder, expanded outline node, dropdown).
pub fn paint_chevron_down(painter: &Painter, center: Pos2, size: f32, color: Color32) {
    let dx = size * 0.40;
    let dy = size * 0.22;
    let stroke = Stroke::new(1.5_f32, color);
    let pts = vec![
        pos2(center.x - dx, center.y - dy),
        pos2(center.x, center.y + dy),
        pos2(center.x + dx, center.y - dy),
    ];
    painter.add(egui::Shape::line(pts, stroke));
}

/// Left arrow `←` (Back navigation, collapse left panel, expand right panel).
pub fn paint_arrow_left(painter: &Painter, center: Pos2, size: f32, color: Color32) {
    let half = size * 0.45;
    let head = size * 0.32;
    let tip = pos2(center.x - half, center.y);
    let tail = pos2(center.x + half, center.y);
    let stroke = Stroke::new(1.6_f32, color);
    painter.line_segment([tip, tail], stroke);
    let pts = vec![
        pos2(tip.x + head, tip.y - head),
        tip,
        pos2(tip.x + head, tip.y + head),
    ];
    painter.add(egui::Shape::line(pts, stroke));
}

/// Right arrow `→` (Forward navigation, expand left panel, collapse right panel).
pub fn paint_arrow_right(painter: &Painter, center: Pos2, size: f32, color: Color32) {
    let half = size * 0.45;
    let head = size * 0.32;
    let tail = pos2(center.x - half, center.y);
    let tip = pos2(center.x + half, center.y);
    let stroke = Stroke::new(1.6_f32, color);
    painter.line_segment([tail, tip], stroke);
    let pts = vec![
        pos2(tip.x - head, tip.y - head),
        tip,
        pos2(tip.x - head, tip.y + head),
    ];
    painter.add(egui::Shape::line(pts, stroke));
}

/// Up arrow `↑` (Move topic up among siblings).
pub fn paint_arrow_up(painter: &Painter, center: Pos2, size: f32, color: Color32) {
    let half = size * 0.44;
    let head = size * 0.30;
    let tip = pos2(center.x, center.y - half);
    let tail = pos2(center.x, center.y + half);
    let stroke = Stroke::new(1.6_f32, color);
    painter.line_segment([tip, tail], stroke);
    let pts = vec![
        pos2(tip.x - head, tip.y + head),
        tip,
        pos2(tip.x + head, tip.y + head),
    ];
    painter.add(egui::Shape::line(pts, stroke));
}

/// Down arrow `↓` (Move topic down among siblings).
pub fn paint_arrow_down(painter: &Painter, center: Pos2, size: f32, color: Color32) {
    let half = size * 0.44;
    let head = size * 0.30;
    let tail = pos2(center.x, center.y - half);
    let tip = pos2(center.x, center.y + half);
    let stroke = Stroke::new(1.6_f32, color);
    painter.line_segment([tail, tip], stroke);
    let pts = vec![
        pos2(tip.x - head, tip.y - head),
        tip,
        pos2(tip.x + head, tip.y - head),
    ];
    painter.add(egui::Shape::line(pts, stroke));
}

/// Indent icon: horizontal lines with a right-pointing triangle pushing inward.
pub fn paint_indent(painter: &Painter, center: Pos2, size: f32, color: Color32) {
    let h = size * 0.42;
    let r = size * 0.48;
    let stroke = Stroke::new(1.4_f32, color);
    painter.line_segment([pos2(center.x - r, center.y - h), pos2(center.x + r, center.y - h)], stroke);
    painter.line_segment([pos2(center.x + r * 0.05, center.y - h * 0.30), pos2(center.x + r, center.y - h * 0.30)], stroke);
    painter.line_segment([pos2(center.x + r * 0.05, center.y + h * 0.30), pos2(center.x + r, center.y + h * 0.30)], stroke);
    painter.line_segment([pos2(center.x - r, center.y + h), pos2(center.x + r, center.y + h)], stroke);
    let arrow = vec![
        pos2(center.x - r, center.y - h * 0.45),
        pos2(center.x - r * 0.28, center.y),
        pos2(center.x - r, center.y + h * 0.45),
    ];
    painter.add(egui::Shape::convex_polygon(arrow, color, Stroke::NONE));
}

/// Collapse outer layer icon (inward fold lines / minus inside frame).
pub fn paint_layers_collapse(painter: &Painter, center: Pos2, size: f32, color: Color32) {
    let h = size * 0.44;
    let r = Rect::from_center_size(center, Vec2::splat(h * 2.0));
    let stroke = Stroke::new(1.4_f32, color);
    painter.rect_stroke(r, Rounding::same(2.5), stroke);
    let m = h * 0.48;
    painter.line_segment([pos2(center.x - m, center.y), pos2(center.x + m, center.y)], stroke);
}

/// Expand next layer icon (outward fold lines / plus inside frame).
pub fn paint_layers_expand(painter: &Painter, center: Pos2, size: f32, color: Color32) {
    let h = size * 0.44;
    let r = Rect::from_center_size(center, Vec2::splat(h * 2.0));
    let stroke = Stroke::new(1.4_f32, color);
    painter.rect_stroke(r, Rounding::same(2.5), stroke);
    let m = h * 0.48;
    painter.line_segment([pos2(center.x - m, center.y), pos2(center.x + m, center.y)], stroke);
    painter.line_segment([pos2(center.x, center.y - m), pos2(center.x, center.y + m)], stroke);
}

/// Outdent icon: horizontal lines with a left-pointing triangle pulling outward.
pub fn paint_outdent(painter: &Painter, center: Pos2, size: f32, color: Color32) {
    let h = size * 0.42;
    let r = size * 0.48;
    let stroke = Stroke::new(1.4_f32, color);
    painter.line_segment([pos2(center.x - r, center.y - h), pos2(center.x + r, center.y - h)], stroke);
    painter.line_segment([pos2(center.x + r * 0.05, center.y - h * 0.30), pos2(center.x + r, center.y - h * 0.30)], stroke);
    painter.line_segment([pos2(center.x + r * 0.05, center.y + h * 0.30), pos2(center.x + r, center.y + h * 0.30)], stroke);
    painter.line_segment([pos2(center.x - r, center.y + h), pos2(center.x + r, center.y + h)], stroke);
    let arrow = vec![
        pos2(center.x - r * 0.28, center.y - h * 0.45),
        pos2(center.x - r, center.y),
        pos2(center.x - r * 0.28, center.y + h * 0.45),
    ];
    painter.add(egui::Shape::convex_polygon(arrow, color, Stroke::NONE));
}

/// Diagonal up-right arrow `↗` (fallback link jump, link test button, backlinks).
pub fn paint_arrow_up_right(painter: &Painter, center: Pos2, size: f32, color: Color32) {
    let half = size * 0.40;
    let head = size * 0.42;
    let p0 = pos2(center.x - half, center.y + half);
    let p1 = pos2(center.x + half, center.y - half);
    let stroke = Stroke::new(1.5_f32, color);
    painter.line_segment([p0, p1], stroke);
    let pts = vec![
        pos2(p1.x - head, p1.y),
        p1,
        pos2(p1.x, p1.y + head),
    ];
    painter.add(egui::Shape::line(pts, stroke));
}

/// Crisp 2x3 dotted drag grip square (outline row reorder handle).
pub fn paint_drag_grip(painter: &Painter, center: Pos2, color: Color32) {
    let dx = 2.1_f32;
    let dy = 3.2_f32;
    let r = 1.15_f32;
    for row in [-1.0_f32, 0.0_f32, 1.0_f32] {
        for col in [-1.0_f32, 1.0_f32] {
            painter.circle_filled(pos2(center.x + col * dx, center.y + row * dy), r, color);
        }
    }
}

/// Crisp checkmark `✓` (selected line-colour swatch).
pub fn paint_checkmark(painter: &Painter, center: Pos2, size: f32, color: Color32) {
    let stroke = Stroke::new(1.8_f32, color);
    let pts = vec![
        pos2(center.x - size * 0.38, center.y + size * 0.04),
        pos2(center.x - size * 0.08, center.y + size * 0.34),
        pos2(center.x + size * 0.42, center.y - size * 0.30),
    ];
    painter.add(egui::Shape::line(pts, stroke));
}

fn button_colors(
    visuals: &egui::Visuals,
    resp: &egui::Response,
    enabled: bool,
    selected: bool,
) -> (Color32, Stroke, Color32) {
    if !enabled {
        (
            visuals.widgets.noninteractive.bg_fill,
            visuals.widgets.noninteractive.bg_stroke,
            visuals.weak_text_color().gamma_multiply(0.55),
        )
    } else if resp.is_pointer_button_down_on() {
        (
            visuals.widgets.active.bg_fill,
            visuals.widgets.active.bg_stroke,
            visuals.widgets.active.fg_stroke.color,
        )
    } else if selected {
        (
            visuals.selection.bg_fill,
            Stroke::new(1.0_f32, visuals.selection.stroke.color.gamma_multiply(0.45)),
            visuals.selection.stroke.color,
        )
    } else if resp.hovered() {
        (
            visuals.widgets.hovered.bg_fill,
            visuals.widgets.hovered.bg_stroke,
            visuals.widgets.hovered.fg_stroke.color,
        )
    } else {
        (
            visuals.widgets.inactive.bg_fill,
            visuals.widgets.inactive.bg_stroke,
            visuals.widgets.inactive.fg_stroke.color,
        )
    }
}

/// A clickable icon + text label button painted with the current egui theme visuals.
pub fn icon_label_button(
    ui: &mut egui::Ui,
    label: &str,
    font: FontId,
    enabled: bool,
    rounding: Rounding,
    paint: impl FnOnce(&Painter, Pos2, Color32),
) -> egui::Response {
    let icon_w = 12.0_f32;
    let gap = 5.0_f32;
    let pad_x = 7.0_f32;
    let height = 22.0_f32;
    let galley = ui.fonts(|f| f.layout_no_wrap(label.to_string(), font, Color32::WHITE));
    let width = pad_x + icon_w + gap + galley.size().x + pad_x;
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, height), sense);
    let (bg, border, fg) = button_colors(ui.visuals(), &resp, enabled, false);

    let painter = ui.painter();
    painter.rect(rect, rounding, bg, border);
    let icon_center = pos2(rect.left() + pad_x + icon_w * 0.5, rect.center().y);
    paint(painter, icon_center, fg);
    let text_pos = pos2(rect.left() + pad_x + icon_w + gap, rect.center().y - galley.size().y * 0.5);
    painter.galley(text_pos, galley, fg);
    resp
}

/// A clickable icon-only button painted with the current egui theme visuals.
pub fn icon_button(
    ui: &mut egui::Ui,
    size: Vec2,
    enabled: bool,
    selected: bool,
    rounding: Rounding,
    paint: impl FnOnce(&Painter, Pos2, Color32),
) -> egui::Response {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(size, sense);
    let (bg, border, fg) = button_colors(ui.visuals(), &resp, enabled, selected);

    let painter = ui.painter();
    painter.rect(rect, rounding, bg, border);
    paint(painter, rect.center(), fg);
    resp
}

/// Menu dropdown button that renders truncated label text on the left and a
/// crisp vector downward chevron on the right (never relying on `▾`).
pub fn dropdown_menu_button<R>(
    ui: &mut egui::Ui,
    label: &str,
    font: FontId,
    max_w: f32,
    rounding: Rounding,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> egui::Response {
    let text_w = ui
        .fonts(|f| f.layout_no_wrap(label.to_string(), font.clone(), Color32::WHITE).size().x);
    let btn_w = (text_w + 28.0).min(max_w).max(36.0);
    let inner = egui::menu::menu_custom_button(
        ui,
        egui::Button::new("").min_size(Vec2::new(btn_w, 22.0)).rounding(rounding),
        add_contents,
    );
    let resp = inner.response;
    let rect = resp.rect;
    let fg = if resp.hovered() || resp.is_pointer_button_down_on() {
        ui.visuals().strong_text_color()
    } else {
        ui.visuals().text_color()
    };

    let text_clip = Rect::from_min_max(
        pos2(rect.left() + 8.0, rect.top()),
        pos2((rect.right() - 18.0).max(rect.left() + 8.0), rect.bottom()),
    );
    let mut job = egui::text::LayoutJob::single_section(
        label.to_string(),
        egui::text::TextFormat {
            font_id: font,
            color: fg,
            ..Default::default()
        },
    );
    job.wrap = egui::text::TextWrapping {
        max_width: text_clip.width().max(1.0),
        max_rows: 1,
        break_anywhere: false,
        overflow_character: Some('…'),
    };
    let galley = ui.fonts(|f| f.layout_job(job));
    let pos = pos2(text_clip.left(), rect.center().y - galley.size().y * 0.5);
    ui.painter().with_clip_rect(text_clip.intersect(ui.clip_rect())).galley(pos, galley, fg);

    let chevron_center = pos2(rect.right() - 10.0, rect.center().y + 0.5);
    paint_chevron_down(ui.painter(), chevron_center, 7.5, fg);
    resp
}
