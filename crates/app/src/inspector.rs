//! Right-hand panel: the selected topic's text, notes, labels and style,
//! plus the sheet's layout and theme.

use bw_core::io::markdown;
use bw_core::model::{BubbleShape, Color, EdgeStyle, LayoutKind, TopicStyle};
use bw_core::theme::{self, THEME_NAMES};
use eframe::egui::{self, CollapsingHeader, ComboBox, RichText, Slider, TextEdit};

use crate::{c32, from_c32, App, Pending};

#[derive(Default)]
pub struct Buffers {
    for_id: String,
    rev: u64,
    title: String,
    link: String,
    notes: String,
    labels: String,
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
    ui.horizontal(|ui| {
        ui.strong("Details");
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.button("»").on_hover_text("Hide this panel").clicked() {
                app.show_inspector = false;
            }
        });
    });
    ui.separator();
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        topic_section(app, ui);
        ui.add_space(6.0);
        ui.separator();
        sheet_section(app, ui);
        if app.vault.tree.is_some() && app.path.is_some() {
            ui.add_space(6.0);
            ui.separator();
            backlinks_section(app, ui);
        }
    });
}

fn topic_section(app: &mut App, ui: &mut egui::Ui) {
    let id = app.selected.clone();
    let ids = app.selection();
    let Some(t) = app.ed.topic(&id).cloned() else { return };
    let b = &mut app.inspector;
    if b.for_id != id || b.rev != app.ed.revision {
        b.for_id = id.clone();
        b.title = t.title.clone();
        b.link = t.link.clone().unwrap_or_default();
        b.notes = t.notes.clone().unwrap_or_default();
        b.labels = t.labels.join(", ");
    }

    let ctx = ui.ctx().clone();
    let mut follow_target: Option<String> = None;
    let mut open_picker = false;

    if ids.len() > 1 {
        ui.heading(format!("{} topics", ids.len()));
        ui.weak("Style changes apply to all selected topics. The style shown is the last one clicked.");
    } else {
        CollapsingHeader::new(RichText::new("Topic").strong()).id_salt("sec_topic").default_open(true).show(ui, |ui| {
            ui.label("Title");
            if ui.add(TextEdit::multiline(&mut b.title).desired_rows(1).desired_width(f32::INFINITY)).changed() {
                app.ed.set_title(&id, &b.title);
            }
            ui.label("Link (map or URL)");
            ui.horizontal(|ui| {
                let w = (ui.available_width() - 78.0).max(60.0);
                if ui
                    .add(TextEdit::singleline(&mut b.link).desired_width(w).hint_text("[[Other Map]] or https://…"))
                    .changed()
                {
                    app.ed.set_link(&id, &b.link);
                }
                if ui
                    .add_enabled(!b.link.trim().is_empty(), egui::Button::new("↗"))
                    .on_hover_text("Open linked map or URL (Ctrl+Enter)")
                    .clicked()
                {
                    follow_target = Some(b.link.trim().to_string());
                }
                if ui.button("Map…").on_hover_text("Pick a map from the vault (Ctrl+L)").clicked() {
                    open_picker = true;
                }
            });
            ui.label("Notes");
            if ui
                .add(
                    TextEdit::multiline(&mut b.notes).desired_rows(4).desired_width(f32::INFINITY).hint_text("Add notes…"),
                )
                .changed()
            {
                app.ed.set_notes(&id, &b.notes);
            }
            let note_links = markdown::extract_inline_links(&b.notes);
            if !note_links.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    ui.weak("Links:");
                    for nl in note_links {
                        if ui
                            .small_button(format!("↗ {}", nl.label))
                            .on_hover_text(&nl.target)
                            .clicked()
                        {
                            follow_target = Some(nl.target);
                        }
                    }
                });
            }
            ui.label("Labels");
            if ui
                .add(TextEdit::singleline(&mut b.labels).desired_width(f32::INFINITY).hint_text("comma, separated"))
                .changed()
            {
                app.ed.set_labels(&id, b.labels.split(',').map(str::to_string).collect());
            }
        });
    }
    if open_picker {
        app.vault.open_link_picker(id.clone());
    }
    if let Some(target) = follow_target {
        app.follow_link(&ctx, &target);
    }
    app.inspector.rev = app.ed.revision;

    // Theme values for this topic, used as the starting point of an override.
    let sheet = app.ed.sheet();
    let th = theme::by_name(&sheet.theme);
    let (depth, branch) = theme::branch_indices(&sheet.root)
        .into_iter()
        .find(|(tid, _, _)| *tid == id)
        .map(|(_, d, b)| (d, b))
        .unwrap_or((0, 0));
    let lines = theme::line_colors(&sheet.root);
    let inherited = TopicStyle { line_color: lines.get(&id).copied(), ..TopicStyle::default() };
    let base = th.resolve(&inherited, depth, branch);
    let shown = th.resolve(&theme::effective_style(&t, &lines), depth, branch);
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
    let any_styled = ids.iter().any(|i| app.ed.topic(i).is_some_and(|t| !t.style.is_empty()));
    if ui.add_enabled(any_styled, egui::Button::new("Reset style")).clicked() {
        changes.push(("reset", Box::new(|s| *s = TopicStyle::default())));
    }
    for (tag, f) in changes {
        app.ed.set_style_many(&ids, tag, |s| f(s));
    }
}

type Change = (&'static str, Box<dyn Fn(&mut TopicStyle)>);

/// A titled section that can be folded away; it remembers whether it is open.
fn section(ui: &mut egui::Ui, title: &str, add: impl FnOnce(&mut egui::Ui)) {
    CollapsingHeader::new(RichText::new(title).strong()).id_salt(("sec", title)).default_open(true).show(ui, add);
}

fn sheet_section(app: &mut App, ui: &mut egui::Ui) {
    section(ui, "Sheet", |ui| sheet_controls(app, ui));
}

fn sheet_controls(app: &mut App, ui: &mut egui::Ui) {
    let sheet = app.ed.sheet();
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
        app.ed.set_layout(l);
        app.fit_pending = true;
    }
    if let Some(t) = new_theme {
        app.ed.set_theme(t);
    }
    if let Some(e) = new_edge {
        app.ed.set_edge_style(e);
    }

    ui.add_space(6.0);
    let n = app.ed.root().count();
    ui.weak(format!("{n} topic{}", if n == 1 { "" } else { "s" }));
}

fn backlinks_section(app: &mut App, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    let bl = app.vault.backlinks.clone();
    let title = format!("Backlinks ({})", bl.len());
    CollapsingHeader::new(RichText::new(title).strong()).id_salt("sec_backlinks").default_open(true).show(ui, |ui| {
        if bl.is_empty() {
            ui.weak("No other maps in this vault link here.");
            return;
        }
        let mut open = None;
        for item in bl {
            let label = if item.count > 1 {
                format!("↗ {} ({})", item.display_name, item.count)
            } else {
                format!("↗ {}", item.display_name)
            };
            if ui
                .selectable_label(false, label)
                .on_hover_text(&item.rel_path)
                .clicked()
            {
                open = Some(item.source);
            }
        }
        if let Some(path) = open {
            app.guard(&ctx, Pending::OpenPath { path, heading: None });
        }
    });
}
