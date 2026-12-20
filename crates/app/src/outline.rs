//! Outline view: the same tree as an indented list, editable in place.
//! It edits through the same editor as the canvas, so both stay in sync.

use eframe::egui::{self, FontId, RichText};

use crate::{canvas, App, Area};

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    ui.horizontal(|ui| {
        ui.heading("Outline");
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let sel = app.selected.clone();
            if ui.small_button("Down").on_hover_text("Move down (Alt+Down)").clicked() {
                app.ed.shift(&sel, 1);
            }
            if ui.small_button("Up").on_hover_text("Move up (Alt+Up)").clicked() {
                app.ed.shift(&sel, -1);
            }
            if ui.small_button("Indent").on_hover_text("Indent (Tab)").clicked() {
                app.ed.indent(&sel);
                app.area = Area::Outline;
            }
            if ui.small_button("Outdent").on_hover_text("Outdent (Shift+Tab)").clicked() {
                app.ed.outdent(&sel);
                app.area = Area::Outline;
            }
        });
    });
    ui.separator();

    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        let rows = app.ed.root().visible_order();
        for (id, depth) in rows {
            let Some(t) = app.ed.topic(&id) else { continue };
            let (title, has_kids, collapsed, has_notes, link) =
                (t.title.clone(), !t.children.is_empty(), t.collapsed, t.notes.is_some(), t.effective_link());
            ui.horizontal(|ui| {
                ui.add_space(depth as f32 * 18.0);
                if has_kids {
                    let icon = if collapsed { "+" } else { "−" };
                    if ui.small_button(icon).on_hover_text("Collapse / expand (Space)").clicked() {
                        app.ed.toggle_collapsed(&id);
                    }
                } else {
                    ui.add_space(20.0);
                }

                let editing_here = app.editing.as_ref().is_some_and(|e| e.id == id && e.area == Area::Outline);
                if editing_here {
                    canvas::title_editor(app, ui, None, FontId::proportional(14.0), canvas::EditLook::Box);
                    return;
                }

                let shown = if title.is_empty() { "(empty)".to_string() } else { title.replace('\n', " ") };
                let mut text = RichText::new(shown);
                if depth == 0 {
                    text = text.strong().size(16.0);
                } else if depth == 1 {
                    text = text.strong();
                }
                let selected = app.selected == id;
                let r = ui.selectable_label(app.is_selected(&id), text);
                if let Some(target) = link {
                    if ui.small_button("↗").on_hover_text(format!("Open link: {target}")).clicked() {
                        app.follow_link(&ctx, &target);
                    }
                }
                if has_notes {
                    ui.weak("(notes)");
                }
                if r.clicked() {
                    app.end_edit(&ctx, true);
                    let mods = ui.input(|i| i.modifiers);
                    if mods.command {
                        app.toggle_select(id.clone());
                    } else if mods.shift {
                        app.select_many(vec![id.clone()], true);
                    } else {
                        app.select(id.clone());
                    }
                    app.area = Area::Outline;
                }
                if r.double_clicked() {
                    app.begin_edit(id.clone(), Area::Outline, None);
                }
                if r.secondary_clicked() && !app.is_selected(&id) {
                    app.select(id.clone());
                    app.area = Area::Outline;
                }
                r.context_menu(|ui| canvas::topic_menu(app, ui));
                if selected && app.reveal_outline {
                    r.scroll_to_me(None);
                    app.reveal_outline = false;
                }
            });
        }
    });
}
