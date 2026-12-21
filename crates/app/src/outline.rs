//! Outline view: the same tree as an indented list, editable in place.
//! It edits through the same editor as the canvas, so both stay in sync.

use bw_core::layout::topic_fallback_link_badge;
use bw_core::richtext::{parse_inline, SpanStyle};
use eframe::egui::{self, pos2, text::LayoutJob, text::TextFormat, Color32, CursorIcon, Rect, Rounding, Sense, Stroke, Vec2};

use crate::{canvas, icons, omarchy, App, Area, View};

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
        let action_btn = |label: &str| egui::Button::new(omarchy::ui_small(label)).rounding(5.0);
        if ui.add(action_btn("Outdent")).on_hover_text("Outdent (Shift+Tab)").clicked() {
            app.tab_mut().ed.outdent(&sel);
            app.tab_mut().area = Area::Outline;
        }
        if ui.add(action_btn("Indent")).on_hover_text("Indent (Tab)").clicked() {
            app.tab_mut().ed.indent(&sel);
            app.tab_mut().area = Area::Outline;
        }
        if ui.add(action_btn("Up")).on_hover_text("Move up (Alt+Up)").clicked() {
            app.tab_mut().ed.shift(&sel, -1);
        }
        if ui.add(action_btn("Down")).on_hover_text("Move down (Alt+Down)").clicked() {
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
                let editing_here = app.editing.as_ref().is_some_and(|e| e.id == id && e.area == Area::Outline);

                if editing_here {
                    ui.horizontal(|ui| {
                        ui.add_space(indent + 18.0);
                        let font = omarchy::font_id(size, base_bold, false, false);
                        let edit_w = (row_w - indent - 22.0).max(48.0);
                        ui.set_max_width(edit_w);
                        canvas::title_editor(app, ui, None, font, canvas::EditLook::Box);
                    });
                    continue;
                }

                let is_sel = app.is_selected(&id);
                let color = if is_sel { sel_fg } else { text_fg };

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
                let text_max_w = (row_w - indent - 22.0 - notes_reserve - badge_reserve).max(48.0);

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

                let (row_rect, row_resp) = ui.allocate_exact_size(Vec2::new(row_w, row_h), Sense::click());
                let text_pos = pos2(row_rect.left() + indent + 18.0, row_rect.top() + (row_h - galley.size().y) * 0.5);
                let link_rects = galley_link_rects(&galley, text_pos, &section_links);

                let chevron_rect = Rect::from_min_size(
                    pos2(row_rect.left() + indent, row_rect.top()),
                    Vec2::new(16.0, row_h.min(26.0)),
                );
                let badge_rect = fallback_badge.as_ref().map(|_| {
                    let bx = row_rect.right() - 18.0;
                    Rect::from_center_size(pos2(bx, row_rect.center().y.min(row_rect.top() + 12.0)), Vec2::splat(16.0))
                });

                let row_hover = hover_pos.filter(|p| row_rect.contains(*p));
                let chevron_hovered = has_kids && row_hover.is_some_and(|p| chevron_rect.expand(2.0).contains(p));
                let badge_hovered = badge_rect.is_some_and(|br| row_hover.is_some_and(|p| br.expand(2.0).contains(p)));
                let hovered_link = if !chevron_hovered && !badge_hovered {
                    row_hover.and_then(|p| link_rects.iter().find(|(r, _)| r.expand(1.5).contains(p)))
                } else {
                    None
                };

                // Row background.
                if is_sel {
                    ui.painter().rect_filled(row_rect, Rounding::same(4.0), sel_bg);
                } else if row_resp.hovered() {
                    ui.painter().rect_filled(row_rect, Rounding::same(4.0), hover_bg);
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

                if row_resp.double_clicked() {
                    let p = row_resp.interact_pointer_pos();
                    let on_chevron = has_kids && p.is_some_and(|pos| chevron_rect.expand(2.0).contains(pos));
                    let on_badge = badge_rect.is_some_and(|br| p.is_some_and(|pos| br.expand(2.0).contains(pos)));
                    if on_chevron {
                        toggle_collapse = Some(id.clone());
                    } else if !on_badge {
                        begin_edit_row = Some(id.clone());
                    }
                } else if row_resp.clicked() {
                    let p = row_resp.interact_pointer_pos();
                    if has_kids && p.is_some_and(|pos| chevron_rect.expand(2.0).contains(pos)) {
                        toggle_collapse = Some(id.clone());
                    } else if let (Some(target), Some(br)) = (&fallback_badge, badge_rect) {
                        if p.is_some_and(|pos| br.expand(2.0).contains(pos)) {
                            follow_link = Some(target.clone());
                        } else {
                            let mods = ui.input(|i| i.modifiers);
                            let clicked_link = if !mods.command && !mods.shift {
                                p.and_then(|pos| link_rects.iter().find(|(r, _)| r.expand(1.5).contains(pos)))
                                    .map(|(_, tgt)| tgt.clone())
                            } else {
                                None
                            };
                            if let Some(t) = clicked_link {
                                follow_link = Some(t);
                            } else {
                                select_row = Some((id.clone(), mods));
                            }
                        }
                    } else {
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
        });

    if let Some(id) = toggle_collapse {
        app.tab_mut().ed.toggle_collapsed(&id);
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
