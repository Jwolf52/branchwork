//! Right-hand panel: the selected topic's text, notes, labels and style,
//! plus the sheet's layout and theme.

use std::sync::Arc;

use bw_core::io::markdown;
use bw_core::model::{BubbleShape, Color, EdgeStyle, LayoutKind, TextAlign, TopicStyle};
use bw_core::richtext;
use bw_core::theme::{self, THEME_NAMES};
use eframe::egui::{self, text::CCursor, text::CCursorRange, CollapsingHeader, ComboBox, RichText, Rounding, Slider, TextEdit, Vec2};

use crate::{c32, from_c32, icons, omarchy, App, TextTarget, NOTES_EDIT_ID};

#[derive(Default)]
pub struct Buffers {
    for_id: String,
    rev: u64,
    title: String,
    link: String,
    pub notes: String,
    labels: String,
    /// Inline sheet rename state local to the inspector: `(tab_idx, sheet_idx, buf, first_frame)`.
    sheet_rename: Option<(usize, usize, String, bool)>,
}

impl Buffers {
    /// Ensures buffers match `topic` when switching topics or after undo/redo.
    pub fn sync_for_topic(&mut self, id: &str, rev: u64, topic: &bw_core::model::Topic) {
        if self.for_id != id || self.rev != rev {
            self.for_id = id.to_string();
            self.title = topic.title.clone();
            self.link = topic.link.clone().unwrap_or_default();
            self.notes = topic.notes.clone().unwrap_or_default();
            self.labels = topic.labels.join(", ");
            self.rev = rev;
        }
    }

    pub fn set_synced_rev(&mut self, rev: u64) {
        self.rev = rev;
    }

    pub fn clear(&mut self) {
        self.for_id.clear();
        self.for_id.shrink_to_fit();
        self.title.clear();
        self.title.shrink_to_fit();
        self.link.clear();
        self.link.shrink_to_fit();
        self.notes.clear();
        self.notes.shrink_to_fit();
        self.labels.clear();
        self.labels.shrink_to_fit();
        self.sheet_rename = None;
    }
}

/// A checkbox to turn an override on, plus a colour button when it is on.
fn color_row(ui: &mut egui::Ui, label: &str, current: Option<Color>, default: Color) -> Option<Option<Color>> {
    let mut out = None;
    ui.horizontal(|ui| {
        let mut on = current.is_some();
        if ui.checkbox(&mut on, label).changed() {
            out = Some(on.then(|| current.unwrap_or(default)));
        }
        if on {
            let mut c = c32(current.unwrap_or(default));
            if ui.color_edit_button_srgba(&mut c).changed() {
                out = Some(Some(from_c32(c)));
            }
        }
    });
    out
}

/// Theme / On / Off choice for an `Option<bool>`.
fn tri_state(ui: &mut egui::Ui, label: &str, value: Option<bool>) -> Option<Option<bool>> {
    let name = |v: Option<bool>| match v {
        None => "Theme",
        Some(true) => "On",
        Some(false) => "Off",
    };
    let mut out = None;
    ComboBox::from_label(label).selected_text(name(value)).show_ui(ui, |ui| {
        for v in [None, Some(true), Some(false)] {
            if ui.selectable_label(value == v, name(v)).clicked() && value != v {
                out = Some(v);
            }
        }
    });
    out
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let panel_w = ui.available_width().max(120.0);
    ui.set_max_width(panel_w);
    let rounding = Rounding::same(5.0);

    // Right-to-left-first header prevents overflow feedback loops into SidePanel width.
    ui.allocate_ui_with_layout(
        Vec2::new(panel_w, 24.0),
        egui::Layout::right_to_left(egui::Align::Center),
        |ui| {
            if icons::icon_button(ui, Vec2::new(22.0, 22.0), true, false, rounding, |p, c, col| {
                icons::paint_arrow_right(p, c, 10.0, col);
            })
            .on_hover_text("Hide Details panel")
            .clicked()
            {
                app.show_inspector = false;
                app.inspector.clear();
            }
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                let rem = ui.available_width().max(20.0);
                ui.set_max_width(rem);
                ui.add(egui::Label::new(omarchy::ui_panel_title("Details")).truncate());
            });
        },
    );
    ui.separator();
    egui::ScrollArea::vertical()
        .id_salt("inspector_scroll")
        .max_width(panel_w)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let inner_w = ui.available_width().max(120.0);
            ui.set_max_width(inner_w);
            ui.spacing_mut().slider_width = (inner_w * 0.42).clamp(50.0, 120.0);
            ui.spacing_mut().combo_width = (inner_w * 0.52).clamp(70.0, 150.0);

            topic_section(app, ui);
            ui.add_space(6.0);
            ui.separator();
            sheet_section(app, ui);
            if app.vault.tree.is_some() && app.tab().path.is_some() {
                ui.add_space(6.0);
                ui.separator();
                backlinks_section(app, ui);
            }
        });
}

fn notes_format_bar(ui: &mut egui::Ui) -> Option<(&'static str, &'static str)> {
    let mut clicked = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(3.0, 3.0);
        let btn = |label: RichText| egui::Button::new(label).min_size(Vec2::new(24.0, 20.0)).rounding(4.0);
        if ui.add(btn(RichText::new("B").font(omarchy::font_id(omarchy::UI_FONT_SMALL, true, false, false)))).on_hover_text("Bold").clicked() {
            clicked = Some(("**", "**"));
        }
        if ui.add(btn(RichText::new("I").font(omarchy::font_id(omarchy::UI_FONT_SMALL, false, true, false)))).on_hover_text("Italic").clicked() {
            clicked = Some(("*", "*"));
        }
        if ui.add(btn(RichText::new("U").underline().size(omarchy::UI_FONT_SMALL))).on_hover_text("Underline").clicked() {
            clicked = Some(("<u>", "</u>"));
        }
        if ui.add(btn(RichText::new("S").strikethrough().size(omarchy::UI_FONT_SMALL))).on_hover_text("Strikethrough").clicked() {
            clicked = Some(("~~", "~~"));
        }
        if ui
            .add(btn(RichText::new("</>").font(omarchy::font_id(10.5, false, false, true))))
            .on_hover_text("Inline code")
            .clicked()
        {
            clicked = Some(("`", "`"));
        }
        if ui.add(btn(RichText::new("HL").strong().size(10.5))).on_hover_text("Highlight").clicked() {
            clicked = Some(("==", "=="));
        }
    });
    clicked
}

fn topic_section(app: &mut App, ui: &mut egui::Ui) {
    let id = app.tab().selected.clone();
    let ids = app.selection();
    let Some(t) = app.tab().ed.topic(&id).cloned() else { return };
    let rev = app.tab().ed.revision;
    let topic_changed = app.inspector.for_id != id;
    app.inspector.sync_for_topic(&id, rev, &t);
    if topic_changed {
        app.notes_cursor = None;
    }

    let ctx = ui.ctx().clone();
    let notes_id = egui::Id::new(NOTES_EDIT_ID);
    let mut follow_target: Option<String> = None;
    let mut open_picker = false;
    let mut pending_notes_format: Option<(&'static str, &'static str)> = None;
    let mut notes_has_focus = false;
    let mut other_field_focused = false;

    if ids.len() > 1 {
        ui.label(omarchy::ui_panel_title(format!("{} topics", ids.len())));
        ui.weak("Style changes apply to all selected topics. The style shown is the last one clicked.");
    } else {
        let b = &mut app.inspector;
        let ed = &mut app.open_tabs[app.active_tab].ed;
        CollapsingHeader::new(omarchy::ui_bold("Topic")).id_salt("sec_topic").default_open(true).show(ui, |ui| {
            let field_w = (ui.available_width() - 2.0).max(60.0);
            ui.label("Title");
            let title_r = ui.add(TextEdit::multiline(&mut b.title).desired_rows(1).desired_width(field_w));
            if title_r.changed() {
                ed.set_title(&id, &b.title);
            }
            if title_r.has_focus() {
                other_field_focused = true;
            }
            ui.label("Link (map or URL)");
            ui.allocate_ui_with_layout(
                Vec2::new((ui.available_width() - 2.0).max(60.0), 22.0),
                egui::Layout::right_to_left(egui::Align::Center),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    if ui.add(egui::Button::new(omarchy::ui_small("Map…")).rounding(5.0)).on_hover_text("Pick a map from the vault (Ctrl+L)").clicked() {
                        open_picker = true;
                    }
                    let has_link = !b.link.trim().is_empty();
                    if icons::icon_button(ui, Vec2::new(22.0, 22.0), has_link, false, Rounding::same(5.0), |p, c, col| {
                        icons::paint_arrow_up_right(p, c, 9.5, col);
                    })
                    .on_hover_text("Open linked map or URL (Ctrl+Enter)")
                    .clicked()
                    {
                        follow_target = Some(b.link.trim().to_string());
                    }
                    let w = (ui.available_width() - 2.0).max(40.0);
                    let link_r = ui.add(
                        TextEdit::singleline(&mut b.link).desired_width(w).hint_text("[[Other Map]] or https://…"),
                    );
                    if link_r.changed() {
                        ed.set_link(&id, &b.link);
                    }
                    if link_r.has_focus() {
                        other_field_focused = true;
                    }
                },
            );
            ui.label("Notes");
            pending_notes_format = notes_format_bar(ui);
            let notes_w = (ui.available_width() - 2.0).max(60.0);
            let notes_r = ui.add(
                TextEdit::multiline(&mut b.notes)
                    .id(notes_id)
                    .desired_rows(4)
                    .desired_width(notes_w)
                    .hint_text("Add notes…"),
            );
            notes_has_focus = notes_r.has_focus();
            if notes_r.changed() {
                ed.set_notes(&id, &b.notes);
            }
            if notes_has_focus && pending_notes_format.is_none() {
                const CMD_SHIFT: egui::Modifiers = egui::Modifiers { shift: true, ..egui::Modifiers::COMMAND };
                pending_notes_format = ui.input_mut(|i| {
                    if i.consume_key(CMD_SHIFT, egui::Key::X) {
                        Some(("~~", "~~"))
                    } else if i.consume_key(CMD_SHIFT, egui::Key::H) {
                        Some(("==", "=="))
                    } else if i.consume_key(egui::Modifiers::COMMAND, egui::Key::B) {
                        Some(("**", "**"))
                    } else if i.consume_key(egui::Modifiers::COMMAND, egui::Key::I) {
                        Some(("*", "*"))
                    } else if i.consume_key(egui::Modifiers::COMMAND, egui::Key::U) {
                        Some(("<u>", "</u>"))
                    } else if i.consume_key(egui::Modifiers::COMMAND, egui::Key::Backtick) {
                        Some(("`", "`"))
                    } else {
                        None
                    }
                });
            }
            let note_links = markdown::extract_inline_links(&b.notes);
            if !note_links.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    ui.weak("Links:");
                    for nl in note_links {
                        if ui
                            .add(
                                egui::Button::new(omarchy::ui_bold(&nl.label).underline())
                                    .frame(false)
                                    .rounding(4.0),
                            )
                            .on_hover_text(&nl.target)
                            .clicked()
                        {
                            follow_target = Some(nl.target);
                        }
                    }
                });
            }
            ui.label("Labels");
            let labels_w = (ui.available_width() - 2.0).max(60.0);
            let labels_r =
                ui.add(TextEdit::singleline(&mut b.labels).desired_width(labels_w).hint_text("comma, separated"));
            if labels_r.changed() {
                ed.set_labels(&id, b.labels.split(',').map(str::to_string).collect());
            }
            if labels_r.has_focus() {
                other_field_focused = true;
            }
        });
        b.set_synced_rev(ed.revision);
    }

    // Track Notes editor cursor range and text target every frame.
    if let Some(state) = egui::TextEdit::load_state(&ctx, notes_id) {
        if let Some(range) = state.cursor.char_range() {
            let [a, c] = range.sorted();
            if notes_has_focus || pending_notes_format.is_some() || app.notes_cursor.is_none() {
                app.notes_cursor = Some((a.index, c.index));
            }
        }
    }
    if notes_has_focus {
        app.last_text_target = TextTarget::Notes;
    } else if other_field_focused && app.last_text_target == TextTarget::Notes {
        app.last_text_target = TextTarget::None;
    }

    if let Some((open, close)) = pending_notes_format {
        app.toggle_inline_in_notes(open, close);
        // Re-sync buffer from the updated topic and return focus with updated selection.
        if let Some(updated) = app.tab().ed.topic(&id) {
            app.inspector.notes = updated.notes.clone().unwrap_or_default();
        }
        app.inspector.set_synced_rev(app.tab().ed.revision);
        ctx.memory_mut(|m| m.request_focus(notes_id));
        if let Some((ns, ne)) = app.notes_cursor {
            if let Some(mut st) = egui::TextEdit::load_state(&ctx, notes_id) {
                st.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(ns), CCursor::new(ne))));
                st.store(&ctx, notes_id);
            }
        }
        ctx.request_repaint();
    }

    if open_picker {
        app.vault.toggle_link_picker(id.clone());
    }
    if let Some(target) = follow_target {
        app.follow_link(&ctx, &target);
    }
    app.inspector.set_synced_rev(app.tab().ed.revision);

    // Theme values for this topic, used as the starting point of an override.
    let sheet = app.tab().ed.sheet();
    let th = theme::by_name(&sheet.theme);
    let (depth, branch) = theme::branch_index_of(&sheet.root, &id).unwrap_or((0, 0));
    let inherited_line = theme::inherited_line_color(&sheet.root, &id);
    let inherited = TopicStyle { line_color: inherited_line, ..TopicStyle::default() };
    let mut eff = t.style.clone();
    eff.line_color = inherited_line;
    let base = th.resolve(&inherited, depth, branch);
    let shown = th.resolve(&eff, depth, branch);
    let st = t.style.clone();

    let mut changes: Vec<Change> = Vec::new();
    section(ui, "Bubble", |ui| {
        let shape_name = |v: Option<BubbleShape>| v.map(BubbleShape::label).unwrap_or("Theme default");
        ComboBox::from_label("Shape")
            .selected_text(match st.shape {
                Some(s) => s.label().to_string(),
                None => format!("Theme ({})", shown.shape.label()),
            })
            .show_ui(ui, |ui| {
                for v in std::iter::once(None).chain(BubbleShape::ALL.into_iter().map(Some)) {
                    if ui.selectable_label(st.shape == v, shape_name(v)).clicked() && st.shape != v {
                        changes.push(("shape", Box::new(move |s| s.shape = v)));
                    }
                }
            });
        if let Some(v) = color_row(ui, "Fill", st.fill, base.fill) {
            changes.push(("fill", Box::new(move |s| s.fill = v)));
        }
        if let Some(v) = color_row(ui, "Border", st.border, base.border) {
            changes.push(("border", Box::new(move |s| s.border = v)));
        }
    });
    section(ui, "Text", |ui| {
        if let Some(v) = color_row(ui, "Colour", st.text_color, base.text) {
            changes.push(("text", Box::new(move |s| s.text_color = v)));
        }
        ui.horizontal(|ui| {
            let mut on = st.font_size.is_some();
            if ui.checkbox(&mut on, "Size").changed() {
                let v = on.then_some(base.font_size);
                changes.push(("size", Box::new(move |s| s.font_size = v)));
            }
            if let Some(mut size) = st.font_size {
                if ui.add(Slider::new(&mut size, 8.0..=48.0).integer()).changed() {
                    changes.push(("size", Box::new(move |s| s.font_size = Some(size))));
                }
            }
        });
        if let Some(v) = tri_state(ui, "Bold", st.bold) {
            changes.push(("bold", Box::new(move |s| s.bold = v)));
        }
        if let Some(v) = tri_state(ui, "Italic", st.italic) {
            changes.push(("italic", Box::new(move |s| s.italic = v)));
        }
        if let Some(v) = tri_state(ui, "Underline", st.underline) {
            changes.push(("underline", Box::new(move |s| s.underline = v)));
        }
        if let Some(v) = tri_state(ui, "Strikethrough", st.strikethrough) {
            changes.push(("strikethrough", Box::new(move |s| s.strikethrough = v)));
        }
        let align_name = |v: Option<TextAlign>| v.map(TextAlign::label).unwrap_or("Theme");
        ComboBox::from_label("Alignment").selected_text(align_name(st.text_align)).show_ui(ui, |ui| {
            for v in std::iter::once(None).chain(TextAlign::ALL.into_iter().map(Some)) {
                if ui.selectable_label(st.text_align == v, align_name(v)).clicked() && st.text_align != v {
                    changes.push(("align", Box::new(move |s| s.text_align = v)));
                }
            }
        });
        ui.horizontal(|ui| {
            let mut on = st.max_width.is_some();
            if ui.checkbox(&mut on, "Wrap width").changed() {
                let v = on.then_some(richtext::default_max_width(depth));
                changes.push(("max_width", Box::new(move |s| s.max_width = v)));
            }
            if let Some(mut mw) = st.max_width {
                if ui.add(Slider::new(&mut mw, 120.0..=600.0).integer()).changed() {
                    changes.push(("max_width", Box::new(move |s| s.max_width = Some(mw))));
                }
            } else {
                ui.weak("Auto");
            }
        });
    });
    section(ui, "Branch lines", |ui| {
        let c = color_row(ui, "Colour", st.line_color, base.branch);
        if let Some(v) = c {
            changes.push(("linecolor", Box::new(move |s| s.line_color = v)));
        }
        ui.weak("Colours the line into this topic and every line below it. Set it on the central topic to colour all lines.");
        let line_name = |v: Option<EdgeStyle>| v.map(EdgeStyle::label).unwrap_or("Sheet default");
        ComboBox::from_label("Style to subtopics").selected_text(line_name(st.line_style)).show_ui(ui, |ui| {
            for v in std::iter::once(None).chain(EdgeStyle::ALL.into_iter().map(Some)) {
                if ui.selectable_label(st.line_style == v, line_name(v)).clicked() && st.line_style != v {
                    changes.push(("line", Box::new(move |s| s.line_style = v)));
                }
            }
        });
    });
    let any_styled = ids.iter().any(|i| app.tab().ed.topic(i).is_some_and(|t| !t.style.is_empty()));
    if ui.add_enabled(any_styled, egui::Button::new("Reset style")).clicked() {
        changes.push(("reset", Box::new(|s| *s = TopicStyle::default())));
    }
    for (tag, f) in changes {
        app.tab_mut().ed.set_style_many(&ids, tag, |s| f(s));
    }
}

type Change = (&'static str, Box<dyn Fn(&mut TopicStyle)>);

/// A titled section that can be folded away; it remembers whether it is open.
fn section(ui: &mut egui::Ui, title: &str, add: impl FnOnce(&mut egui::Ui)) {
    CollapsingHeader::new(omarchy::ui_bold(title)).id_salt(("sec", title)).default_open(true).show(ui, add);
}

fn sheet_section(app: &mut App, ui: &mut egui::Ui) {
    section(ui, "Sheet", |ui| sheet_controls(app, ui));
}

fn sheet_controls(app: &mut App, ui: &mut egui::Ui) {
    let tab_idx = app.active_tab;
    let active_idx = app.tab().ed.active;
    let sheet_titles: Vec<String> = app.tab().ed.doc.sheets.iter().map(|s| s.title.clone()).collect();
    let sheet_count = sheet_titles.len();
    let active_title = sheet_titles.get(active_idx).cloned().unwrap_or_default();

    // Clear stale inline rename state if the user switched tabs or sheets.
    if app.inspector.sheet_rename.as_ref().is_some_and(|(t, s, _, _)| *t != tab_idx || *s != active_idx) {
        app.inspector.sheet_rename = None;
    }

    let mut switch_sheet = None;
    ComboBox::from_label("Sheet")
        .selected_text(&active_title)
        .show_ui(ui, |ui| {
            for (i, title) in sheet_titles.iter().enumerate() {
                if ui.selectable_label(i == active_idx, title).clicked() && i != active_idx {
                    switch_sheet = Some(i);
                }
            }
        });
    if let Some(i) = switch_sheet {
        let tab = app.tab_mut();
        tab.ed.select_sheet(i);
        tab.selected = tab.ed.root().id.clone();
        tab.fit_pending = true;
    }

    let mut add_sheet = false;
    let mut delete_sheet = false;
    let mut start_rename = false;
    let mut commit_rename: Option<String> = None;
    let mut cancel_rename = false;

    if let Some((_, _, ref mut buf, ref mut first_frame)) = app.inspector.sheet_rename {
        ui.allocate_ui_with_layout(
            Vec2::new((ui.available_width() - 2.0).max(60.0), 22.0),
            egui::Layout::right_to_left(egui::Align::Center),
            |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                if ui.small_button("OK").clicked() {
                    commit_rename = Some(buf.trim().to_string());
                }
                let w = (ui.available_width() - 2.0).max(40.0);
                let r = ui.add(
                    TextEdit::singleline(buf)
                        .id(egui::Id::new("bw-inspector-sheet-rename"))
                        .desired_width(w),
                );
                if *first_frame {
                    r.request_focus();
                    *first_frame = false;
                }
                let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
                let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
                if esc {
                    cancel_rename = true;
                } else if enter || r.lost_focus() {
                    commit_rename = Some(buf.trim().to_string());
                }
            },
        );
    } else {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
            if ui.add(egui::Button::new(omarchy::ui_small("+ Sheet")).rounding(5.0)).clicked() {
                add_sheet = true;
            }
            if ui.add(egui::Button::new(omarchy::ui_small("Rename")).rounding(5.0)).clicked() {
                start_rename = true;
            }
            if ui
                .add_enabled(sheet_count > 1, egui::Button::new(omarchy::ui_small("Delete")).rounding(5.0))
                .on_hover_text("Delete the current sheet")
                .clicked()
            {
                delete_sheet = true;
            }
        });
    }

    if cancel_rename {
        app.inspector.sheet_rename = None;
    } else if let Some(new_name) = commit_rename {
        if !new_name.is_empty() {
            app.tab_mut().ed.rename_sheet(active_idx, &new_name);
        }
        app.inspector.sheet_rename = None;
    } else if start_rename {
        app.inspector.sheet_rename = Some((tab_idx, active_idx, active_title, true));
    }
    if add_sheet {
        let tab = app.tab_mut();
        tab.ed.add_sheet();
        tab.selected = tab.ed.root().id.clone();
        tab.fit_pending = true;
    }
    if delete_sheet {
        let tab = app.tab_mut();
        tab.ed.delete_sheet(active_idx);
        tab.selected = tab.ed.root().id.clone();
        tab.fit_pending = true;
    }

    ui.add_space(4.0);

    let sheet = app.tab().ed.sheet();
    let (layout, theme_name, edge) = (sheet.layout, sheet.theme.clone(), sheet.edge_style);

    let mut new_layout = None;
    ComboBox::from_label("Layout").selected_text(layout.label()).show_ui(ui, |ui| {
        for l in LayoutKind::ALL {
            if ui.selectable_label(layout == l, l.label()).clicked() {
                new_layout = Some(l);
            }
        }
    });
    let mut new_theme = None;
    ComboBox::from_label("Theme").selected_text(theme::display_label(&theme_name)).show_ui(ui, |ui| {
        for &name in THEME_NAMES {
            if ui.selectable_label(theme_name.eq_ignore_ascii_case(name), theme::display_label(name)).clicked() {
                new_theme = Some(name);
            }
        }
    });
    let mut new_edge = None;
    ComboBox::from_label("Lines").selected_text(edge.label()).show_ui(ui, |ui| {
        for e in EdgeStyle::ALL {
            if ui.selectable_label(edge == e, e.label()).clicked() {
                new_edge = Some(e);
            }
        }
    });
    if let Some(l) = new_layout {
        app.tab_mut().ed.set_layout(l);
        app.tab_mut().fit_pending = true;
    }
    if let Some(t) = new_theme {
        app.tab_mut().ed.set_theme(t);
    }
    if let Some(e) = new_edge {
        app.tab_mut().ed.set_edge_style(e);
    }

    ui.add_space(6.0);
    let n = app.tab().ed.root().count();
    ui.weak(format!("{n} topic{}", if n == 1 { "" } else { "s" }));
}

fn backlinks_section(app: &mut App, ui: &mut egui::Ui) {
    let bl = Arc::clone(&app.vault.backlinks);
    let title = format!("Backlinks ({})", bl.len());
    CollapsingHeader::new(omarchy::ui_bold(title)).id_salt("sec_backlinks").default_open(true).show(ui, |ui| {
        if bl.is_empty() {
            ui.weak("No other maps in this vault link here.");
            return;
        }
        let mut open = None;
        for item in bl.iter() {
            let label = if item.count > 1 {
                format!("{} ({})", item.display_name, item.count)
            } else {
                item.display_name.clone()
            };
            let row_w = ui.available_width().max(60.0);
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(row_w, 20.0), egui::Sense::click());
            if resp.hovered() {
                ui.painter().rect_filled(rect, Rounding::same(4.0), ui.visuals().widgets.hovered.weak_bg_fill);
            }
            let icon_col = if resp.hovered() { app.accent() } else { ui.visuals().weak_text_color() };
            icons::paint_arrow_up_right(ui.painter(), egui::pos2(rect.left() + 7.0, rect.center().y), 8.5, icon_col);
            let text_rect = egui::Rect::from_min_max(egui::pos2(rect.left() + 18.0, rect.top()), rect.max);
            ui.allocate_new_ui(
                egui::UiBuilder::new().max_rect(text_rect).layout(egui::Layout::left_to_right(egui::Align::Center)),
                |ui| {
                    ui.set_clip_rect(text_rect.intersect(ui.clip_rect()));
                    ui.add(
                        egui::Label::new(omarchy::ui_body(label).underline())
                            .truncate()
                            .selectable(false),
                    );
                },
            );
            if resp.on_hover_text(&item.rel_path).clicked() {
                open = Some(item.source.clone());
            }
        }
        if let Some(path) = open {
            app.open_file_at(path, None);
        }
    });
}
