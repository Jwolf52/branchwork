//! Outline view: the same tree as an indented list, editable in place.
//! It edits through the same editor as the canvas, so both stay in sync.

use bw_core::layout::topic_fallback_link_badge;
use bw_core::model::TopicId;
use bw_core::richtext::{parse_inline, SpanStyle};
use eframe::egui::{
    self, pos2, text::LayoutJob, text::TextFormat, Color32, CursorIcon, PointerButton, Rect, Rounding, Sense,
    Stroke, Vec2,
};

use crate::{canvas, icons, omarchy, App, Area, TopicDrag, View};

/// Builds a wrapped `LayoutJob` for an outline row with full inline rich text
/// styling and Obsidian-style bold + underlined links, returning the per-section
/// link targets so bold+underlined link spans are directly clickable.
fn topic_layout_job(
    title: &str,
    size: f32,
    base_bold: bool,
    whole_link: Option<&str>,
    color: Color32,
    max_width: f32,
) -> (LayoutJob, Vec<Option<String>>) {
    let shown = if title.is_empty() { "(empty)" } else { title };
    let base = SpanStyle { bold: base_bold, ..Default::default() };
    let paras = parse_inline(shown, base, whole_link);
    let hl_bg = Color32::from_rgba_unmultiplied(255, 224, 102, 110);
    let code_bg = color.gamma_multiply(0.14);
    let has_bold = omarchy::has_bold_font();
    let has_italic = omarchy::has_italic_font();
    let has_bold_italic = omarchy::has_bold_italic_font();

    let mut job = LayoutJob::default();
    job.wrap.max_width = max_width.max(32.0);
    let mut section_links: Vec<Option<String>> = Vec::new();
    let mut wrote_any = false;
    for para in &paras {
        if wrote_any && para.iter().any(|s| !s.text.is_empty()) {
            job.append(
                " ",
                0.0,
                TextFormat {
                    font_id: omarchy::font_id(size, base_bold, false, false),
                    color,
                    ..Default::default()
                },
            );
            section_links.push(None);
        }
        for span in para {
            if span.text.is_empty() {
                continue;
            }
            wrote_any = true;
            let s = span.style;
            let font_id = omarchy::font_id(size, s.bold, s.italic, s.code);
            let italics = s.italic
                && !s.code
                && if s.bold {
                    !has_bold_italic && (has_bold || !has_italic)
                } else {
                    !has_italic
                };
            let underline = if s.underline || s.is_link {
                Stroke::new(if s.is_link { 1.3_f32 } else { 1.0_f32 }, color)
            } else {
                Stroke::NONE
            };
            let strikethrough = if s.strikethrough { Stroke::new(1.0_f32, color) } else { Stroke::NONE };
            let background = if s.highlight {
                hl_bg
            } else if s.code {
                code_bg
            } else {
                Color32::TRANSPARENT
            };
            job.append(
                &span.text,
                0.0,
                TextFormat {
                    font_id,
                    color,
                    background,
                    italics,
                    underline,
                    strikethrough,
                    ..Default::default()
                },
            );
            let target = if s.is_link && !span.text.trim().is_empty() {
                span.link_target.clone()
            } else {
                None
            };
            section_links.push(target);
        }
    }
    (job, section_links)
}

/// Computes clickable screen rects for each contiguous link span in a laid-out galley.
fn galley_link_rects(
    galley: &egui::Galley,
    origin: egui::Pos2,
    section_links: &[Option<String>],
) -> Vec<(Rect, String)> {
    let mut out: Vec<(Rect, String)> = Vec::new();
    for row in &galley.rows {
        let mut cur: Option<(Rect, String)> = None;
        for g in &row.glyphs {
            let link = section_links.get(g.section_index as usize).and_then(|o| o.as_deref());
            match (link, &mut cur) {
                (Some(tgt), Some((r, cur_tgt))) if cur_tgt == tgt => {
                    *r = r.union(g.logical_rect().translate(origin.to_vec2()));
                }
                (Some(tgt), _) => {
                    if let Some(prev) = cur.take() {
                        out.push(prev);
                    }
                    cur = Some((g.logical_rect().translate(origin.to_vec2()), tgt.to_string()));
                }
                (None, _) => {
                    if let Some(prev) = cur.take() {
                        out.push(prev);
                    }
                }
            }
        }
        if let Some(prev) = cur.take() {
            out.push(prev);
        }
    }
    out
}

pub fn show(app: &mut App, ui: &mut egui::Ui, can_collapse: bool) {
    let ctx = ui.ctx().clone();
    let panel_w = ui.available_width().max(100.0);
    ui.set_max_width(panel_w);
    let rounding = Rounding::same(5.0);

    // Header matching Vault and Details panels.
    ui.allocate_ui_with_layout(
        Vec2::new(panel_w, 24.0),
        egui::Layout::right_to_left(egui::Align::Center),
        |ui| {
            if can_collapse
                && icons::icon_button(ui, Vec2::new(22.0, 22.0), true, false, rounding, |p, c, col| {
                    icons::paint_arrow_left(p, c, 10.0, col);
                })
                .on_hover_text("Hide outline")
                .clicked()
            {
                app.tab_mut().view = View::Map;
            }
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                let rem = ui.available_width().max(20.0);
                ui.set_max_width(rem);
                ui.add(egui::Label::new(omarchy::ui_panel_title("Outline")).truncate());
            });
        },
    );

    ui.add_space(2.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
        let sel = app.tab().selected.clone();
        let (can_up, can_down, can_indent, can_outdent) = app.move_action_availability();
        let font = egui::FontId::proportional(omarchy::UI_FONT_SMALL);
        if icons::icon_label_button(ui, "Outdent", font.clone(), can_outdent, rounding, |p, c, col| {
            icons::paint_outdent(p, c, 11.0, col);
        })
        .on_hover_text("Outdent (Shift+Tab)")
        .clicked()
        {
            app.tab_mut().ed.outdent(&sel);
            app.tab_mut().area = Area::Outline;
        }
        if icons::icon_label_button(ui, "Indent", font.clone(), can_indent, rounding, |p, c, col| {
            icons::paint_indent(p, c, 11.0, col);
        })
        .on_hover_text("Indent (Tab)")
        .clicked()
        {
            app.tab_mut().ed.indent(&sel);
            app.tab_mut().area = Area::Outline;
        }
        if icons::icon_label_button(ui, "Up", font.clone(), can_up, rounding, |p, c, col| {
            icons::paint_arrow_up(p, c, 10.5, col);
        })
        .on_hover_text("Move up (Alt+Up)")
        .clicked()
        {
            app.tab_mut().ed.shift(&sel, -1);
        }
        if icons::icon_label_button(ui, "Down", font, can_down, rounding, |p, c, col| {
            icons::paint_arrow_down(p, c, 10.5, col);
        })
        .on_hover_text("Move down (Alt+Down)")
        .clicked()
        {
            app.tab_mut().ed.shift(&sel, 1);
        }
    });
    ui.separator();

    let accent = app.accent();
    let mut follow_link: Option<String> = None;
    let mut toggle_collapse: Option<String> = None;
    let mut select_row: Option<(String, egui::Modifiers)> = None;
    let mut begin_edit_row: Option<String> = None;
    let mut secondary_select: Option<String> = None;
    let mut start_drag: Option<(TopicId, egui::Pos2)> = None;
    let mut row_rects: Vec<(TopicId, usize, Rect)> = Vec::new();
    let mut outline_drop: Option<OutlineDrop> = None;

    let active_drag_id = app.outline_drag.as_ref().map(|d| d.id.clone());
    let active_drag_pos = if let Some(d) = &mut app.outline_drag {
        if let Some(p) = ctx.pointer_interact_pos().or_else(|| ui.input(|i| i.pointer.hover_pos())) {
            d.pos = p;
        }
        ctx.set_cursor_icon(CursorIcon::Grabbing);
        Some(d.pos)
    } else {
        None
    };

    egui::ScrollArea::vertical()
        .id_salt("outline_scroll")
        .max_width(panel_w)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let row_w = ui.available_width().max(80.0);
            ui.set_max_width(row_w);
            ui.spacing_mut().item_spacing.y = 2.0;
            let rows = app.tab().ed.root().visible_order();
            let active_selected = app.tab().selected.clone();
            let hover_pos = ui.input(|i| i.pointer.hover_pos());
            let weak_col = ui.visuals().weak_text_color();
            let hover_bg = ui.visuals().widgets.hovered.weak_bg_fill;
            let sel_bg = ui.visuals().selection.bg_fill;
            let sel_fg = ui.visuals().selection.stroke.color;
            let text_fg = ui.visuals().text_color();

            for (id, depth) in rows {
                let Some(t) = app.tab().ed.topic(&id) else { continue };
                let (title, has_kids, collapsed, has_notes, explicit_link, fallback_badge, style_bold) = (
                    t.title.clone(),
                    !t.children.is_empty(),
                    t.collapsed,
                    t.notes.is_some(),
                    t.link.clone(),
                    topic_fallback_link_badge(t),
                    t.style.bold,
                );
                let size = if depth == 0 { 14.5 } else { omarchy::UI_FONT_BODY };
                let base_bold = style_bold.unwrap_or(depth <= 1);
                let indent = (depth as f32 * 16.0).min((row_w * 0.45).max(0.0));
                let grip_w = if depth > 0 { 14.0 } else { 0.0 };
                let editing_here = app.editing.as_ref().is_some_and(|e| e.id == id && e.area == Area::Outline);

                if editing_here {
                    ui.horizontal(|ui| {
                        ui.add_space(indent + grip_w + 18.0);
                        let font = omarchy::font_id(size, base_bold, false, false);
                        let edit_w = (row_w - indent - grip_w - 22.0).max(48.0);
                        ui.set_max_width(edit_w);
                        canvas::title_editor(app, ui, None, font, canvas::EditLook::Box);
                    });
                    continue;
                }

                let is_sel = app.is_selected(&id);
                let is_being_dragged = active_drag_id.as_deref() == Some(id.as_str());
                let color = if is_being_dragged {
                    weak_col
                } else if is_sel {
                    sel_fg
                } else {
                    text_fg
                };

                let notes_galley = has_notes.then(|| {
                    ui.fonts(|f| {
                        f.layout_no_wrap(
                            "(notes)".to_string(),
                            egui::FontId::proportional(omarchy::UI_FONT_SMALL),
                            weak_col,
                        )
                    })
                });
                let notes_reserve = notes_galley.as_ref().map_or(0.0, |g| g.size().x + 6.0);
                let badge_reserve = if fallback_badge.is_some() { 22.0 } else { 0.0 };
                let text_max_w = (row_w - indent - grip_w - 22.0 - notes_reserve - badge_reserve).max(48.0);

                let (job, section_links) = topic_layout_job(
                    &title,
                    size,
                    base_bold,
                    explicit_link.as_deref(),
                    color,
                    text_max_w,
                );
                let galley = ui.fonts(|f| f.layout_job(job));
                let row_h = galley.size().y.max(20.0) + 4.0;

                let (row_rect, row_resp) = ui.allocate_exact_size(Vec2::new(row_w, row_h), Sense::click_and_drag());
                row_rects.push((id.clone(), depth, row_rect));

                let grip_rect = (depth > 0).then(|| {
                    Rect::from_min_size(
                        pos2(row_rect.left() + indent, row_rect.top()),
                        Vec2::new(grip_w, row_h.min(26.0)),
                    )
                });
                let chevron_rect = Rect::from_min_size(
                    pos2(row_rect.left() + indent + grip_w, row_rect.top()),
                    Vec2::new(16.0, row_h.min(26.0)),
                );
                let text_pos = pos2(
                    row_rect.left() + indent + grip_w + 18.0,
                    row_rect.top() + (row_h - galley.size().y) * 0.5,
                );
                let link_rects = galley_link_rects(&galley, text_pos, &section_links);
                let badge_rect = fallback_badge.as_ref().map(|_| {
                    let bx = row_rect.right() - 18.0;
                    Rect::from_center_size(pos2(bx, row_rect.center().y.min(row_rect.top() + 12.0)), Vec2::splat(16.0))
                });

                let row_hover = if active_drag_id.is_none() {
                    hover_pos.filter(|p| row_rect.contains(*p))
                } else {
                    None
                };
                let grip_hovered = grip_rect.is_some_and(|gr| row_hover.is_some_and(|p| gr.expand(2.0).contains(p)));
                let chevron_hovered = has_kids && row_hover.is_some_and(|p| chevron_rect.expand(2.0).contains(p));
                let badge_hovered = badge_rect.is_some_and(|br| row_hover.is_some_and(|p| br.expand(2.0).contains(p)));
                let hovered_link = if !grip_hovered && !chevron_hovered && !badge_hovered {
                    row_hover.and_then(|p| link_rects.iter().find(|(r, _)| r.expand(1.5).contains(p)))
                } else {
                    None
                };

                // Row background.
                if is_sel && !is_being_dragged {
                    ui.painter().rect_filled(row_rect, Rounding::same(4.0), sel_bg);
                } else if row_hover.is_some() {
                    ui.painter().rect_filled(row_rect, Rounding::same(4.0), hover_bg);
                }

                // Dotted grip square shown on hover (or while dragging this row).
                if let Some(gr) = grip_rect {
                    if row_hover.is_some() || is_being_dragged {
                        let g_col = if is_being_dragged || grip_hovered {
                            accent
                        } else {
                            weak_col
                        };
                        if grip_hovered && active_drag_id.is_none() {
                            ui.painter().rect_filled(
                                gr.shrink2(Vec2::new(1.0, 2.0)),
                                Rounding::same(3.0),
                                accent.gamma_multiply(0.14),
                            );
                        }
                        icons::paint_drag_grip(ui.painter(), pos2(gr.center().x, row_rect.top() + 12.0), g_col);
                    }
                    if grip_hovered {
                        ctx.set_cursor_icon(CursorIcon::Grab);
                        egui::show_tooltip_at_pointer(
                            &ctx,
                            ui.layer_id(),
                            ui.id().with(("outline_grip_tip", &id)),
                            |ui| {
                                ui.label("Drag to reorder");
                            },
                        );
                    }
                }

                // Subtle highlight behind hovered clickable link text.
                if let Some((lr, _)) = hovered_link {
                    ui.painter().rect_filled(lr.expand2(Vec2::new(2.0, 0.5)), Rounding::same(3.0), accent.gamma_multiply(0.18));
                    ctx.set_cursor_icon(CursorIcon::PointingHand);
                } else if chevron_hovered || badge_hovered {
                    ctx.set_cursor_icon(CursorIcon::PointingHand);
                }

                // Fold chevron (vector, never missing glyphs).
                if has_kids {
                    let c_col = if chevron_hovered { ui.visuals().strong_text_color() } else { weak_col };
                    let c_center = pos2(chevron_rect.center().x, row_rect.top() + 12.0);
                    if collapsed {
                        icons::paint_chevron_right(ui.painter(), c_center, 8.0, c_col);
                    } else {
                        icons::paint_chevron_down(ui.painter(), c_center, 8.0, c_col);
                    }
                    if chevron_hovered {
                        egui::show_tooltip_at_pointer(
                            &ctx,
                            ui.layer_id(),
                            ui.id().with(("outline_fold_tip", &id)),
                            |ui| {
                                ui.label("Collapse / expand (Space)");
                            },
                        );
                    }
                }

                ui.painter().galley(text_pos, galley, color);

                if let Some(ng) = notes_galley {
                    let nx = (row_rect.right() - badge_reserve - ng.size().x - 4.0).max(text_pos.x + 8.0);
                    let ny = row_rect.top() + (row_h.min(24.0) - ng.size().y) * 0.5;
                    ui.painter().galley(pos2(nx, ny), ng, weak_col);
                }

                if let (Some(target), Some(br)) = (&fallback_badge, badge_rect) {
                    let b_col = if badge_hovered { accent } else { ui.visuals().text_color() };
                    let b_bg = if badge_hovered { accent.gamma_multiply(0.18) } else { b_col.gamma_multiply(0.12) };
                    ui.painter().rect(br, Rounding::same(4.0), b_bg, Stroke::new(1.0_f32, b_col.gamma_multiply(0.45)));
                    icons::paint_arrow_up_right(ui.painter(), br.center(), 8.5, b_col);
                    if badge_hovered {
                        egui::show_tooltip_at_pointer(
                            &ctx,
                            ui.layer_id(),
                            ui.id().with(("outline_badge_tip", &id)),
                            |ui| {
                                ui.label(canvas::link_tooltip(app, target));
                            },
                        );
                    }
                }

                if let Some((_, target)) = hovered_link {
                    egui::show_tooltip_at_pointer(
                        &ctx,
                        ui.layer_id(),
                        ui.id().with(("outline_link_tip", &id)),
                        |ui| {
                            ui.label(canvas::link_tooltip(app, target));
                        },
                    );
                }

                if depth > 0 && row_resp.drag_started_by(PointerButton::Primary) {
                    if let Some(origin) = ctx.input(|i| i.pointer.press_origin()) {
                        let on_chevron = has_kids && chevron_rect.expand(2.0).contains(origin);
                        let on_badge = badge_rect.is_some_and(|br| br.expand(2.0).contains(origin));
                        if !on_chevron && !on_badge {
                            start_drag = Some((id.clone(), origin));
                        }
                    }
                }

                if row_resp.double_clicked() {
                    let p = row_resp.interact_pointer_pos();
                    let on_chevron = has_kids && p.is_some_and(|pos| chevron_rect.expand(2.0).contains(pos));
                    let on_badge = badge_rect.is_some_and(|br| p.is_some_and(|pos| br.expand(2.0).contains(pos)));
                    let on_grip = grip_rect.is_some_and(|gr| p.is_some_and(|pos| gr.expand(2.0).contains(pos)));
                    if on_chevron {
                        toggle_collapse = Some(id.clone());
                    } else if !on_badge && !on_grip {
                        begin_edit_row = Some(id.clone());
                    }
                } else if row_resp.clicked() {
                    let p = row_resp.interact_pointer_pos();
                    let on_grip = grip_rect.is_some_and(|gr| p.is_some_and(|pos| gr.expand(2.0).contains(pos)));
                    let on_badge = match (&fallback_badge, badge_rect) {
                        (Some(target), Some(br)) if p.is_some_and(|pos| br.expand(2.0).contains(pos)) => {
                            follow_link = Some(target.clone());
                            true
                        }
                        _ => false,
                    };
                    if has_kids && p.is_some_and(|pos| chevron_rect.expand(2.0).contains(pos)) {
                        toggle_collapse = Some(id.clone());
                    } else if !on_badge && !on_grip {
                        let mods = ui.input(|i| i.modifiers);
                        let clicked_link = if !mods.command && !mods.shift {
                            p.and_then(|pos| link_rects.iter().find(|(r, _)| r.expand(1.5).contains(pos)))
                                .map(|(_, tgt)| tgt.clone())
                        } else {
                            None
                        };
                        if let Some(target) = clicked_link {
                            follow_link = Some(target);
                        } else {
                            select_row = Some((id.clone(), mods));
                        }
                    }
                }
                if row_resp.secondary_clicked() && !is_sel {
                    secondary_select = Some(id.clone());
                }
                row_resp.context_menu(|ui| canvas::topic_menu(app, ui));
                if active_selected == id && app.tab().reveal_outline {
                    row_resp.scroll_to_me(None);
                    app.tab_mut().reveal_outline = false;
                }
            }

            // Compute and paint drag-and-drop indicator inside the scroll area.
            if let (Some(drag_id), Some(drag_pos)) = (&active_drag_id, active_drag_pos) {
                outline_drop = compute_outline_drop(app, drag_id, drag_pos, &row_rects, row_w);
                if let Some(drop) = &outline_drop {
                    match drop {
                        OutlineDrop::Reorder { line_y, indent_x, right_x, .. } => {
                            let stroke = Stroke::new(2.5_f32, accent);
                            ui.painter().line_segment([pos2(*indent_x, *line_y), pos2(*right_x, *line_y)], stroke);
                            ui.painter().circle_filled(pos2(*indent_x, *line_y), 3.5, accent);
                        }
                        OutlineDrop::Reparent { rect, .. } => {
                            ui.painter().rect_stroke(*rect, Rounding::same(4.0), Stroke::new(2.0_f32, accent));
                        }
                    }
                }
            }
        });

    // Drag ghost pill following the pointer (drawn on a foreground layer).
    if let (Some(drag_id), Some(drag_pos)) = (&active_drag_id, active_drag_pos) {
        if let Some(t) = app.tab().ed.topic(drag_id) {
            let extra = app.tab().multi.len().saturating_sub(1);
            let title = if t.title.is_empty() { "(empty)" } else { t.title.as_str() };
            let label = if extra > 0 { format!("{title} (+{extra})") } else { title.to_string() };
            let fg = ctx.style().visuals.strong_text_color();
            let bg = ctx.style().visuals.window_fill.gamma_multiply(0.92);
            let font = omarchy::font_id(omarchy::UI_FONT_BODY, false, false, false);
            let g = ctx.fonts(|f| f.layout_no_wrap(label, font, fg));
            let pill = Rect::from_min_size(drag_pos + Vec2::new(12.0, -g.size().y * 0.5 - 4.0), g.size() + Vec2::new(16.0, 8.0));
            let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::new("outline_drag_ghost")));
            painter.rect(pill, Rounding::same(6.0), bg, Stroke::new(1.5_f32, accent));
            painter.galley(pill.min + Vec2::new(8.0, 4.0), g, fg);
        }
    }

    if let Some((id, origin)) = start_drag {
        app.end_edit(&ctx, true);
        if !app.is_selected(&id) {
            app.select(id.clone());
        }
        app.tab_mut().area = Area::Outline;
        app.outline_drag = Some(TopicDrag { id, pos: origin });
    } else if app.outline_drag.is_some() && !ctx.input(|i| i.pointer.primary_down()) {
        if let Some(d) = app.outline_drag.take() {
            if let Some(drop) = outline_drop {
                let action = match drop {
                    OutlineDrop::Reorder { parent, index, .. } => crate::DropAction::Reorder { parent, index },
                    OutlineDrop::Reparent { target, .. } => crate::DropAction::Reparent { target },
                };
                app.apply_topic_drop(&ctx, &d.id, action);
            }
        }
    }

    if let Some(id) = toggle_collapse {
        app.toggle_collapsed(&id);
    }
    if let Some(target) = follow_link {
        app.end_edit(&ctx, true);
        app.follow_link(&ctx, &target);
    } else if let Some(id) = begin_edit_row {
        app.begin_edit(id, Area::Outline, None);
    } else if let Some((id, mods)) = select_row {
        app.end_edit(&ctx, true);
        if mods.command {
            app.toggle_select(id);
        } else if mods.shift {
            app.select_many(vec![id], true);
        } else {
            app.select(id);
        }
        app.tab_mut().area = Area::Outline;
    } else if let Some(id) = secondary_select {
        app.select(id);
        app.tab_mut().area = Area::Outline;
    }
}

enum OutlineDrop {
    Reorder { parent: TopicId, index: usize, line_y: f32, indent_x: f32, right_x: f32 },
    Reparent { target: TopicId, rect: Rect },
}

/// Returns the bottom Y coordinate of `row_idx`'s visible subtree in `rows`.
fn subtree_bottom_y(rows: &[(TopicId, usize, Rect)], row_idx: usize) -> f32 {
    let base_depth = rows[row_idx].1;
    let mut bottom = rows[row_idx].2.bottom();
    for &(_, d, r) in &rows[row_idx + 1..] {
        if d <= base_depth {
            break;
        }
        bottom = r.bottom();
    }
    bottom
}

/// Resolves an outline drag position to either a reorder insertion line or a
/// reparent target row, prioritizing same-branch reordering across siblings.
fn compute_outline_drop(
    app: &App,
    drag_id: &str,
    drag_pos: egui::Pos2,
    rows: &[(TopicId, usize, Rect)],
    row_w: f32,
) -> Option<OutlineDrop> {
    if rows.is_empty() {
        return None;
    }
    let root = app.tab().ed.root();
    let (drag_parent, _) = root.parent_of(drag_id)?;
    let dragged_topic = app.tab().ed.topic(drag_id)?;

    let row_idx = rows
        .iter()
        .position(|(_, _, r)| drag_pos.y <= r.bottom() + 1.0)
        .unwrap_or(rows.len() - 1);
    let (target_id, target_depth, target_rect) = &rows[row_idx];
    let target_depth = *target_depth;
    let target_rect = *target_rect;

    if *target_id == root.id {
        if !app.is_selected(&root.id) && !dragged_topic.contains(&root.id) {
            return Some(OutlineDrop::Reparent { target: root.id.clone(), rect: target_rect });
        }
        return None;
    }

    let indent_x_for = |depth: usize| {
        let indent = (depth as f32 * 16.0).min((row_w * 0.45).max(0.0));
        let grip_w = if depth > 0 { 14.0 } else { 0.0 };
        target_rect.left() + indent + grip_w
    };
    let right_x = target_rect.right() - 4.0;

    if dragged_topic.contains(target_id) || app.is_selected(target_id) {
        return None;
    }

    // 1. Direct sibling of the dragged topic: top half inserts before, bottom half after.
    if let Some((t_parent, t_idx)) = root.parent_of(target_id) {
        if t_parent == drag_parent {
            let before = drag_pos.y < target_rect.center().y;
            let (index, line_y) = if before {
                (t_idx, target_rect.top() - 1.0)
            } else {
                (t_idx + 1, subtree_bottom_y(rows, row_idx) + 1.0)
            };
            if app.reorder_is_noop(drag_id, &drag_parent, index) {
                return None;
            }
            return Some(OutlineDrop::Reorder {
                parent: drag_parent,
                index,
                line_y,
                indent_x: indent_x_for(target_depth),
                right_x,
            });
        }
    }

    // 2. Non-sibling row: if pulled left into the dragged topic's branch level
    // while over a sibling's subtree, reorder relative to that sibling.
    let drag_depth = root.depth_of(drag_id).unwrap_or(1);
    if target_depth > drag_depth {
        let drag_indent_x = indent_x_for(drag_depth);
        if drag_pos.x < drag_indent_x + 28.0 {
            if let Some((sib_row_idx, (sib_id, sib_depth, sib_rect))) = rows[..row_idx]
                .iter()
                .enumerate()
                .rev()
                .find(|(_, (rid, _, _))| root.parent_of(rid).is_some_and(|(p, _)| p == drag_parent))
            {
                let (_, sib_idx) = root.parent_of(sib_id)?;
                let sub_bottom = subtree_bottom_y(rows, sib_row_idx);
                let before = drag_pos.y < (sib_rect.top() + sub_bottom) * 0.5;
                let (index, line_y) = if before {
                    (sib_idx, sib_rect.top() - 1.0)
                } else {
                    (sib_idx + 1, sub_bottom + 1.0)
                };
                if app.reorder_is_noop(drag_id, &drag_parent, index) {
                    return None;
                }
                return Some(OutlineDrop::Reorder {
                    parent: drag_parent,
                    index,
                    line_y,
                    indent_x: indent_x_for(*sib_depth),
                    right_x,
                });
            }
        }
    }

    // 3. Otherwise allow reordering around the hovered row or nesting inside it.
    if let Some((t_parent, t_idx)) = root.parent_of(target_id) {
        let frac = ((drag_pos.y - target_rect.top()) / target_rect.height().max(1.0)).clamp(0.0, 1.0);
        if frac < 0.25 {
            if app.reorder_is_noop(drag_id, &t_parent, t_idx) {
                return None;
            }
            return Some(OutlineDrop::Reorder {
                parent: t_parent,
                index: t_idx,
                line_y: target_rect.top() - 1.0,
                indent_x: indent_x_for(target_depth),
                right_x,
            });
        } else if frac > 0.75 {
            let idx = t_idx + 1;
            if app.reorder_is_noop(drag_id, &t_parent, idx) {
                return None;
            }
            return Some(OutlineDrop::Reorder {
                parent: t_parent,
                index: idx,
                line_y: subtree_bottom_y(rows, row_idx) + 1.0,
                indent_x: indent_x_for(target_depth),
                right_x,
            });
        }
    }

    Some(OutlineDrop::Reparent { target: target_id.clone(), rect: target_rect })
}
