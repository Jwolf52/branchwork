//! Menu bar, toolbar, sheet tabs, status line and the shortcuts window.

use bw_core::model::{BubbleShape, EdgeStyle, LayoutKind};
use bw_core::theme::THEME_NAMES;
use eframe::egui::{self, RichText};

use crate::files::ExportKind;
use crate::settings::UiTheme;
use crate::{c32, canvas, keys, App, Pending, View};

pub fn top_bar(app: &mut App, ctx: &egui::Context) {
    egui::TopBottomPanel::top("menu").show(ctx, |ui| {
        egui::menu::bar(ui, |ui| {
            ui.menu_button("File", |ui| file_menu(app, ui));
            ui.menu_button("Edit", |ui| edit_menu(app, ui));
            ui.menu_button("View", |ui| view_menu(app, ui));
            ui.menu_button("Format", |ui| format_menu(app, ui));
            ui.menu_button("Help", |ui| {
                if ui.button("Keyboard shortcuts").clicked() {
                    app.show_help = true;
                    ui.close_menu();
                }
            });
        });
        ui.add_space(2.0);
        toolbar(app, ui);
        ui.add_space(2.0);
    });
    help_window(app, ctx);
}

fn file_menu(app: &mut App, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    if ui.button("New\tCtrl+N").clicked() {
        ui.close_menu();
        app.guard(&ctx, Pending::New);
    }
    if ui.button("Open or import…\tCtrl+O").clicked() {
        ui.close_menu();
        app.guard(&ctx, Pending::Open);
    }
    if ui.button("Open vault…\tCtrl+Shift+O").clicked() {
        ui.close_menu();
        app.open_vault_dialog(&ctx);
    }
    let discovered = app.vault.discovered.clone();
    if !discovered.is_empty() {
        ui.menu_button("Obsidian vaults", |ui| {
            for v in discovered {
                let active = app.vault.root().is_some_and(|r| r == v.path.as_path());
                if ui.radio(active, &v.name).on_hover_text(v.path.display().to_string()).clicked() {
                    app.vault.open_vault(v.path);
                    app.show_vault_panel = true;
                    ui.close_menu();
                }
            }
        });
    }
    if ui.button("Quick switcher…\tCtrl+P").clicked() {
        ui.close_menu();
        app.vault.open_quick_switcher();
    }
    ui.separator();
    if ui.button("Save\tCtrl+S").clicked() {
        ui.close_menu();
        app.save(&ctx);
    }
    if ui.button("Save as…\tCtrl+Shift+S").clicked() {
        ui.close_menu();
        app.save_as(&ctx);
    }
    ui.menu_button("Export current sheet", |ui| {
        for k in ExportKind::ALL {
            if ui.button(k.label()).clicked() {
                ui.close_menu();
                app.export(&ctx, k);
            }
        }
    });
    ui.separator();
    if ui.button("Quit").clicked() {
        ui.close_menu();
        app.guard(&ctx, Pending::Quit);
    }
}

fn edit_menu(app: &mut App, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    if ui.add_enabled(app.ed.can_undo(), egui::Button::new("Undo\tCtrl+Z")).clicked() {
        app.undo(&ctx);
        ui.close_menu();
    }
    if ui.add_enabled(app.ed.can_redo(), egui::Button::new("Redo\tCtrl+Y")).clicked() {
        app.redo(&ctx);
        ui.close_menu();
    }
    if ui.button("Select all\tCtrl+A").clicked() {
        let all = app.ed.root().visible_order().into_iter().map(|(id, _)| id).collect();
        app.select_many(all, false);
        ui.close_menu();
    }
    ui.separator();
    canvas::topic_menu(app, ui);
}

fn view_menu(app: &mut App, ui: &mut egui::Ui) {
    for (v, name) in [(View::Map, "Map\tCtrl+1"), (View::Both, "Map and outline\tCtrl+2"), (View::Outline, "Outline\tCtrl+3")] {
        if ui.radio(app.view == v, name).clicked() {
            app.view = v;
            ui.close_menu();
        }
    }
    ui.separator();
    ui.checkbox(&mut app.show_vault_panel, "Vault files (left)\tCtrl+B");
    ui.checkbox(&mut app.show_inspector, "Details panel (right)");
    ui.separator();
    ui.label(RichText::new("Interface").weak());
    let ctx = ui.ctx().clone();
    for (t, name) in [
        (UiTheme::Omarchy, "Follow Omarchy"),
        (UiTheme::System, "Follow system"),
        (UiTheme::Light, "Light"),
        (UiTheme::Dark, "Dark"),
    ] {
        if ui.radio(app.ui_theme == t, name).clicked() {
            app.set_ui_theme(&ctx, t);
            ui.close_menu();
        }
    }
    ui.separator();
    if ui.button("Zoom in\tCtrl++").clicked() {
        canvas::zoom_step(app, 1.2);
    }
    if ui.button("Zoom out\tCtrl+-").clicked() {
        canvas::zoom_step(app, 1.0 / 1.2);
    }
    if ui.button("Fit map\tCtrl+0").clicked() {
        app.fit_pending = true;
        ui.close_menu();
    }
    if ui.button("Expand all").clicked() {
        app.ed.expand_all();
        ui.close_menu();
    }
}

/// Colours offered in Format ▸ Line colour (the Details panel has a full picker).
const LINE_SWATCHES: [u32; 12] = [
    0xe07a5f, 0xf2a541, 0xe9c46a, 0x81b29a, 0x2a9d8f, 0x3d85c6, 0x7aa2f7, 0x8e6cbf, 0xd16ba5, 0x9c6644, 0x555555,
    0xbbbbbb,
];

fn format_menu(app: &mut App, ui: &mut egui::Ui) {
    ui.menu_button("Layout", |ui| {
        for l in LayoutKind::ALL {
            if ui.radio(app.ed.sheet().layout == l, l.label()).clicked() {
                app.ed.set_layout(l);
                app.fit_pending = true;
                ui.close_menu();
            }
        }
    });
    ui.menu_button("Theme", |ui| {
        for &name in THEME_NAMES {
            if ui.radio(app.ed.sheet().theme.eq_ignore_ascii_case(name), bw_core::theme::display_label(name)).clicked() {
                app.ed.set_theme(name);
                ui.close_menu();
            }
        }
    });
    ui.menu_button("Line style", |ui| {
        for e in EdgeStyle::ALL {
            if ui.radio(app.ed.sheet().edge_style == e, e.label()).clicked() {
                app.ed.set_edge_style(e);
                ui.close_menu();
            }
        }
    });
    ui.separator();

    let ids = app.selection();
    let target = if ids.len() > 1 { format!("{} selected topics", ids.len()) } else { "the selected topic".into() };
    let current = app.ed.topic(&app.selected).map(|t| t.style.clone()).unwrap_or_default();

    ui.menu_button("Bubble shape", |ui| {
        ui.label(RichText::new(format!("For {target}")).weak());
        for v in std::iter::once(None).chain(BubbleShape::ALL.into_iter().map(Some)) {
            let name = v.map(BubbleShape::label).unwrap_or("Theme default");
            if ui.radio(current.shape == v, name).clicked() {
                app.ed.set_style_many(&ids, "shape", |s| s.shape = v);
                ui.close_menu();
            }
        }
    });
    ui.menu_button("Line colour", |ui| {
        ui.label(RichText::new(format!("Branch lines of {target}")).weak());
        if ui.radio(current.line_color.is_none(), "Theme colours").clicked() {
            app.ed.set_style_many(&ids, "linecolor", |s| s.line_color = None);
            ui.close_menu();
        }
        ui.add_space(4.0);
        egui::Grid::new("line_swatches").spacing([4.0, 4.0]).show(ui, |ui| {
            for (i, hex) in LINE_SWATCHES.iter().enumerate() {
                let col = bw_core::Color::rgb((hex >> 16) as u8, (hex >> 8) as u8, *hex as u8);
                let chosen = current.line_color == Some(col);
                let b = egui::Button::new(if chosen { "✔" } else { "" })
                    .fill(c32(col))
                    .min_size(egui::vec2(24.0, 24.0));
                if ui.add(b).on_hover_text(col.to_hex()).clicked() {
                    app.ed.set_style_many(&ids, "linecolor", |s| s.line_color = Some(col));
                    ui.close_menu();
                }
                if i % 6 == 5 {
                    ui.end_row();
                }
            }
        });
        ui.add_space(4.0);
        ui.label(RichText::new("Select the central topic to colour every line.\nMore colours: Details panel, Branch lines.").weak().small());
    });
    if ui.button("Reset style").clicked() {
        app.ed.set_style_many(&ids, "reset", |s| *s = Default::default());
        ui.close_menu();
    }
}

fn toolbar(app: &mut App, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    ui.horizontal(|ui| {
        if ui
            .add_enabled(app.vault.can_back(), egui::Button::new("←"))
            .on_hover_text("Back to previous map (Alt+Left)")
            .clicked()
        {
            app.navigate_back(&ctx);
        }
        if ui
            .add_enabled(app.vault.can_forward(), egui::Button::new("→"))
            .on_hover_text("Forward to next map (Alt+Right)")
            .clicked()
        {
            app.navigate_forward(&ctx);
        }
        ui.separator();
        ui.selectable_value(&mut app.view, View::Map, "Map");
        ui.selectable_value(&mut app.view, View::Both, "Map + Outline");
        ui.selectable_value(&mut app.view, View::Outline, "Outline");
        ui.separator();
        if ui.button("+ Subtopic").on_hover_text("Tab").clicked() {
            keys::add_child(app);
        }
        if ui.button("+ Sibling").on_hover_text("Enter").clicked() {
            keys::add_sibling(app);
        }
        let is_root = app.selected == app.ed.root().id;
        if ui.add_enabled(!is_root, egui::Button::new("Delete")).on_hover_text("Del").clicked() {
            keys::delete(app);
        }
        ui.separator();
        if ui.add_enabled(app.ed.can_undo(), egui::Button::new("Undo")).clicked() {
            app.undo(&ctx);
        }
        if ui.add_enabled(app.ed.can_redo(), egui::Button::new("Redo")).clicked() {
            app.redo(&ctx);
        }
        ui.separator();
        if ui.button("Link").on_hover_text("Link selected topic to another map or URL (Ctrl+L)").clicked() {
            let sel = app.selected.clone();
            app.vault.open_link_picker(sel);
        }
        if ui.button("Fit").on_hover_text("Ctrl+0").clicked() {
            app.fit_pending = true;
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let label = match app.ui_theme {
                UiTheme::Omarchy => "Theme: Omarchy",
                UiTheme::Light => "Theme: Light",
                UiTheme::Dark => "Theme: Dark",
                UiTheme::System => "Theme: System",
            };
            if ui
                .button(label)
                .on_hover_text("Cycle interface theme (Omarchy / Light / Dark)")
                .clicked()
            {
                let next = match app.ui_theme {
                    UiTheme::Omarchy => if app.omarchy.light { UiTheme::Dark } else { UiTheme::Light },
                    UiTheme::Light | UiTheme::Dark | UiTheme::System => UiTheme::Omarchy,
                };
                app.set_ui_theme(&ctx, next);
            }
        });
    });
}

pub fn bottom_bar(app: &mut App, ctx: &egui::Context) {
    egui::TopBottomPanel::bottom("sheets").show(ctx, |ui| {
        ui.horizontal(|ui| {
            let n = app.ed.doc.sheets.len();
            let mut select = None;
            let mut delete = None;
            for i in 0..n {
                if let Some((idx, buf)) = &mut app.renaming_sheet {
                    if *idx == i {
                        let r = ui.add(egui::TextEdit::singleline(buf).desired_width(110.0));
                        r.request_focus();
                        if r.lost_focus() {
                            let (idx, buf) = app.renaming_sheet.take().unwrap();
                            if !ui.input(|i| i.key_pressed(egui::Key::Escape)) && !buf.trim().is_empty() {
                                app.ed.rename_sheet(idx, buf.trim());
                            }
                        }
                        continue;
                    }
                }
                let title = app.ed.doc.sheets[i].title.clone();
                let r = ui.selectable_label(app.ed.active == i, &title);
                if r.clicked() {
                    select = Some(i);
                }
                if r.double_clicked() {
                    app.renaming_sheet = Some((i, title.clone()));
                }
                r.context_menu(|ui| {
                    if ui.button("Rename").clicked() {
                        app.renaming_sheet = Some((i, title.clone()));
                        ui.close_menu();
                    }
                    if ui.add_enabled(n > 1, egui::Button::new("Delete sheet")).clicked() {
                        delete = Some(i);
                        ui.close_menu();
                    }
                });
            }
            if ui.small_button("+").on_hover_text("New sheet").clicked() {
                app.end_edit(ctx, true);
                app.ed.add_sheet();
                app.selected = app.ed.root().id.clone();
                app.fit_pending = true;
            }
            if let Some(i) = select {
                if i != app.ed.active {
                    app.end_edit(ctx, true);
                    app.ed.select_sheet(i);
                    app.selected = app.ed.root().id.clone();
                    app.fit_pending = true;
                }
            }
            if let Some(i) = delete {
                app.end_edit(ctx, true);
                app.ed.delete_sheet(i);
                app.selected = app.ed.root().id.clone();
                app.fit_pending = true;
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.weak(format!("{:.0}%", app.cam.zoom * 100.0));
                if let Some((_, t)) = &mut app.status {
                    if *t < 0.0 {
                        *t = ctx.input(|i| i.time);
                    }
                }
                if let Some((msg, t)) = &app.status {
                    if ctx.input(|i| i.time) - t < 6.0 {
                        ui.label(msg);
                        ctx.request_repaint_after(std::time::Duration::from_millis(500));
                    }
                }
            });
        });
    });
}

fn help_window(app: &mut App, ctx: &egui::Context) {
    let mut open = app.show_help;
    egui::Window::new("Keyboard shortcuts").open(&mut open).resizable(false).show(ctx, |ui| {
        egui::Grid::new("keys").striped(true).show(ui, |ui| {
            for (k, what) in [
                ("Tab", "Add subtopic (outline: indent)"),
                ("Shift+Tab", "Add parent (outline: outdent)"),
                ("Enter", "Add sibling / finish editing"),
                ("Shift+Enter", "New line while editing"),
                ("Click selected topic, F2, or type", "Edit title in the bubble"),
                ("Esc", "Cancel editing / clear multi-selection"),
                ("Delete", "Delete selected topics"),
                ("Space", "Fold / unfold"),
                ("Click the knob where branches meet", "Fold / unfold that topic"),
                ("Drag on empty space", "Select topics with a box"),
                ("Ctrl+click / Shift+click", "Add or remove a topic from the selection"),
                ("Ctrl+A", "Select all topics"),
                ("Arrows", "Move between topics"),
                ("Alt+Up / Alt+Down", "Move topic among siblings"),
                ("Ctrl+C / X / V", "Copy, cut, paste (text and Markdown paste as topics)"),
                ("Ctrl+Z / Ctrl+Y", "Undo / redo"),
                ("Pinch, Ctrl+scroll, Ctrl+ +/-", "Zoom"),
                ("Ctrl+0", "Fit map"),
                ("Ctrl+1 / 2 / 3", "Map, map + outline, outline"),
                ("Right/middle-drag, scroll, or drag the central topic", "Pan"),
                ("Drag topic onto topic", "Move as subtopic (moves all selected)"),
                ("Ctrl+N / O / S", "New, open, save"),
                ("Ctrl+Shift+O", "Open folder as vault"),
                ("Ctrl+B", "Show / hide vault files sidebar"),
                ("Ctrl+P", "Quick switcher (jump to any map in vault)"),
                ("Ctrl+L", "Link selected topic to another map or URL"),
                ("Ctrl+Enter / click ↗", "Open the topic's linked map or URL"),
                ("Alt+Left / Alt+Right", "Back / forward between opened maps"),
            ] {
                ui.label(RichText::new(k).strong());
                ui.label(what);
                ui.end_row();
            }
        });
    });
    app.show_help = open;
}
