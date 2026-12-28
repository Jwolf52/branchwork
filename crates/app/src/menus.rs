//! Menu bar, toolbar, browser-style bottom tab bar, status line and shortcuts window.

use bw_core::model::{BubbleShape, EdgeStyle, LayoutKind, TextAlign};
use bw_core::theme::{self, Resolved, THEME_NAMES};
use eframe::egui::{self, Align, Color32, FontId, Layout, Margin, Rect, RichText, Rounding, Sense, Stroke, Vec2};

use crate::files::ExportKind;
use crate::settings::UiTheme;
use crate::{c32, canvas, icons, keys, omarchy, App, FormatAction, Pending, View};

/// Colours offered in Format ▸ Line colour (the Details panel has a full picker).
const LINE_SWATCHES: [u32; 12] = [
    0xe07a5f, 0xf2a541, 0xe9c46a, 0x81b29a, 0x2a9d8f, 0x3d85c6, 0x7aa2f7, 0x8e6cbf, 0xd16ba5, 0x9c6644, 0x555555,
    0xbbbbbb,
];

const MAX_TAB_TITLE_CHARS: usize = 22;
const TAB_HEIGHT: f32 = 24.0;

fn ui_theme_label(theme: UiTheme) -> &'static str {
    match theme {
        UiTheme::System => "System",
        UiTheme::Light => "Light",
        UiTheme::Dark => "Dark",
    }
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        return s.to_string();
    }
    let keep = max_chars.saturating_sub(1);
    let mut out: String = s.chars().take(keep).collect();
    out.push('…');
    out
}

/// Resolves the active tab's primary selected topic style against the sheet theme,
/// matching [`App::apply_format_action`] so active button states stay in sync.
fn resolve_selected(app: &App) -> Resolved {
    let tab = app.tab();
    let sheet = tab.ed.sheet();
    let th = theme::by_name(&sheet.theme);
    let topic = tab.ed.topic(&tab.selected);
    let (depth, branch) = theme::branch_index_of(&sheet.root, &tab.selected).unwrap_or((0, 0));
    let inherited = theme::inherited_line_color(&sheet.root, &tab.selected);
    match topic {
        Some(t) => {
            let mut st = t.style.clone();
            st.line_color = inherited;
            th.resolve(&st, depth, branch)
        }
        None => th.resolve(&Default::default(), depth, branch),
    }
}

fn ui_theme_radios(app: &mut App, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    for (t, name, tip) in [
        (UiTheme::System, "System", "Follow Omarchy / OS theme live"),
        (UiTheme::Light, "Light", "Always use the light interface"),
        (UiTheme::Dark, "Dark", "Always use the dark interface"),
    ] {
        if ui.radio(app.ui_theme == t, name).on_hover_text(tip).clicked() {
            app.set_ui_theme(&ctx, t);
            ui.close_menu();
        }
    }
}

pub fn top_bar(app: &mut App, ctx: &egui::Context) {
    let show_tb = app.top_bar.show_toolbar && app.top_bar.any_toolbar_items();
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
            if app.top_bar.theme_button {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let font = egui::TextStyle::Button.resolve(ui.style());
                    let rounding = ui.visuals().widgets.inactive.rounding;
                    icons::dropdown_menu_button(
                        ui,
                        ui_theme_label(app.ui_theme),
                        font,
                        140.0,
                        rounding,
                        |ui| ui_theme_radios(app, ui),
                    )
                    .on_hover_text("Interface theme — System follows Omarchy / OS theme live");
                });
            }
        });
        if show_tb {
            ui.add_space(2.0);
            toolbar(app, ui);
            ui.add_space(2.0);
        }
    });
    help_window(app, ctx);
}

fn file_menu(app: &mut App, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    if ui.button("New map tab\tCtrl+T").clicked() {
        ui.close_menu();
        app.new_tab(&ctx);
    }
    if ui.button("Open or import…\tCtrl+O").clicked() {
        ui.close_menu();
        app.open_dialog(&ctx);
    }
    if ui.button("Close tab\tCtrl+W").clicked() {
        ui.close_menu();
        app.request_close_tab(&ctx, app.active_tab);
    }
    let can_reopen = !app.closed_tabs.is_empty();
    if ui
        .add_enabled(can_reopen, egui::Button::new("Reopen closed tab\tCtrl+Shift+T"))
        .clicked()
    {
        ui.close_menu();
        app.reopen_closed_tab(&ctx);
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
    ui.menu_button("Vault", |ui| {
        if ui.button("Open folder as vault…\tCtrl+Shift+O").clicked() {
            ui.close_menu();
            app.open_vault_dialog(&ctx);
        }
        let discovered = std::sync::Arc::clone(&app.vault.discovered);
        if !discovered.is_empty() {
            ui.menu_button("Obsidian vaults", |ui| {
                for v in discovered.iter() {
                    let active = app.vault.root().is_some_and(|r| r == v.path.as_path());
                    if ui
                        .radio(active, &v.name)
                        .on_hover_text(v.path.display().to_string())
                        .clicked()
                    {
                        app.vault.open_vault(v.path.clone());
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
        ui.checkbox(&mut app.show_vault_panel, "Show vault sidebar\tCtrl+Shift+B");
        if app.vault.tree.is_some() {
            ui.separator();
            if ui.button("Close vault").clicked() {
                app.vault.close_vault();
                app.show_vault_panel = false;
                ui.close_menu();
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
    if ui
        .add_enabled(app.tab().ed.can_undo(), egui::Button::new("Undo\tCtrl+Z"))
        .clicked()
    {
        app.undo(&ctx);
        ui.close_menu();
    }
    if ui
        .add_enabled(app.tab().ed.can_redo(), egui::Button::new("Redo\tCtrl+Y"))
        .clicked()
    {
        app.redo(&ctx);
        ui.close_menu();
    }
    if ui.button("Select all\tCtrl+A").clicked() {
        let all = app.tab().ed.root().visible_order().into_iter().map(|(id, _)| id).collect();
        app.select_many(all, false);
        ui.close_menu();
    }
    ui.separator();
    canvas::topic_menu(app, ui);
    ui.separator();
    if ui.button("Preferences…\tCtrl+,").clicked() {
        app.show_preferences = true;
        ui.close_menu();
    }
}

fn view_menu(app: &mut App, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    for (v, name) in [
        (View::Map, "Map\tCtrl+1"),
        (View::Both, "Map and outline\tCtrl+2"),
        (View::Outline, "Outline\tCtrl+3"),
    ] {
        if ui.radio(app.tab().view == v, name).clicked() {
            app.tab_mut().view = v;
            ui.close_menu();
        }
    }
    ui.separator();
    ui.checkbox(&mut app.show_vault_panel, "Vault sidebar (left)\tCtrl+Shift+B");
    ui.checkbox(&mut app.show_inspector, "Details panel (right)");
    ui.separator();
    if ui.add_enabled(app.vault.can_back(), egui::Button::new("Back\tAlt+Left")).clicked() {
        app.navigate_back(&ctx);
        ui.close_menu();
    }
    if ui.add_enabled(app.vault.can_forward(), egui::Button::new("Forward\tAlt+Right")).clicked() {
        app.navigate_forward(&ctx);
        ui.close_menu();
    }
    ui.separator();
    if ui.button("Zoom in\tCtrl++").clicked() {
        canvas::zoom_step(app, 1.2);
    }
    if ui.button("Zoom out\tCtrl+-").clicked() {
        canvas::zoom_step(app, 1.0 / 1.2);
    }
    if ui.button("Fit map\tCtrl+0").clicked() {
        app.tab_mut().fit_pending = true;
        ui.close_menu();
    }
    if ui.add_enabled(app.tab().ed.can_collapse_layer(), egui::Button::new("Collapse outer layer")).clicked() {
        app.collapse_layer();
        ui.close_menu();
    }
    if ui.add_enabled(app.tab().ed.can_expand_layer(), egui::Button::new("Expand next layer")).clicked() {
        app.expand_layer();
        ui.close_menu();
    }
    if ui.button("Expand all").clicked() {
        app.expand_all();
        ui.close_menu();
    }
    ui.separator();
    if ui.button("Preferences…\tCtrl+,").clicked() {
        app.show_preferences = true;
        ui.close_menu();
    }
}

fn text_format_menu(app: &mut App, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    let resolved = resolve_selected(app);
    if ui.selectable_label(resolved.bold, "Bold\tCtrl+B").clicked() {
        app.apply_format_action(&ctx, FormatAction::Bold);
        ui.close_menu();
    }
    if ui.selectable_label(resolved.italic, "Italic\tCtrl+I").clicked() {
        app.apply_format_action(&ctx, FormatAction::Italic);
        ui.close_menu();
    }
    if ui.selectable_label(resolved.text_underline, "Underline\tCtrl+U").clicked() {
        app.apply_format_action(&ctx, FormatAction::Underline);
        ui.close_menu();
    }
    if ui.selectable_label(resolved.strikethrough, "Strikethrough\tCtrl+Shift+X").clicked() {
        app.apply_format_action(&ctx, FormatAction::Strikethrough);
        ui.close_menu();
    }
    if ui.button("Inline code\tCtrl+`").clicked() {
        app.apply_format_action(&ctx, FormatAction::Code);
        ui.close_menu();
    }
    if ui.button("Highlight\tCtrl+Shift+H").clicked() {
        app.apply_format_action(&ctx, FormatAction::Highlight);
        ui.close_menu();
    }
    ui.separator();
    if ui.button("Increase size").clicked() {
        app.apply_format_action(&ctx, FormatAction::SizeDelta(2));
    }
    if ui.button("Decrease size").clicked() {
        app.apply_format_action(&ctx, FormatAction::SizeDelta(-2));
    }
    ui.separator();
    for align in TextAlign::ALL {
        let label = format!("Align {}", align.label().to_ascii_lowercase());
        if ui.radio(resolved.text_align == align, label).clicked() {
            app.apply_format_action(&ctx, FormatAction::Align(align));
            ui.close_menu();
        }
    }
}

fn format_menu(app: &mut App, ui: &mut egui::Ui) {
    ui.menu_button("Layout", |ui| {
        for l in LayoutKind::ALL {
            if ui.radio(app.tab().ed.sheet().layout == l, l.label()).clicked() {
                app.tab_mut().ed.set_layout(l);
                app.tab_mut().fit_pending = true;
                ui.close_menu();
            }
        }
    });
    ui.menu_button("Map theme", |ui| {
        for &name in THEME_NAMES {
            if ui
                .radio(
                    app.tab().ed.sheet().theme.eq_ignore_ascii_case(name),
                    bw_core::theme::display_label(name),
                )
                .clicked()
            {
                app.tab_mut().ed.set_theme(name);
                ui.close_menu();
            }
        }
    });
    ui.menu_button("Line style", |ui| {
        for e in EdgeStyle::ALL {
            if ui.radio(app.tab().ed.sheet().edge_style == e, e.label()).clicked() {
                app.tab_mut().ed.set_edge_style(e);
                ui.close_menu();
            }
        }
    });
    ui.separator();

    ui.menu_button("Text", |ui| text_format_menu(app, ui));

    let ids = app.selection();
    let target = if ids.len() > 1 {
        format!("{} selected topics", ids.len())
    } else {
        "the selected topic".into()
    };
    let current = app.tab().ed.topic(&app.tab().selected).map(|t| t.style.clone()).unwrap_or_default();

    ui.menu_button("Bubble shape", |ui| {
        ui.label(RichText::new(format!("For {target}")).weak());
        for v in std::iter::once(None).chain(BubbleShape::ALL.into_iter().map(Some)) {
            let name = v.map(BubbleShape::label).unwrap_or("Theme default");
            if ui.radio(current.shape == v, name).clicked() {
                app.tab_mut().ed.set_style_many(&ids, "shape", |s| s.shape = v);
                ui.close_menu();
            }
        }
    });
    ui.menu_button("Line colour", |ui| {
        ui.label(RichText::new(format!("Branch lines of {target}")).weak());
        if ui.radio(current.line_color.is_none(), "Theme colours").clicked() {
            app.tab_mut().ed.set_style_many(&ids, "linecolor", |s| s.line_color = None);
            ui.close_menu();
        }
        ui.add_space(4.0);
        egui::Grid::new("line_swatches").spacing([4.0, 4.0]).show(ui, |ui| {
            for (i, hex) in LINE_SWATCHES.iter().enumerate() {
                let col = bw_core::Color::rgb((hex >> 16) as u8, (hex >> 8) as u8, *hex as u8);
                let chosen = current.line_color == Some(col);
                let b = egui::Button::new("")
                    .fill(c32(col))
                    .min_size(egui::vec2(24.0, 24.0));
                let r = ui.add(b).on_hover_text(col.to_hex());
                if chosen {
                    let ink = c32(bw_core::theme::contrast_ink(col));
                    icons::paint_checkmark(ui.painter(), r.rect.center(), 12.0, ink);
                }
                if r.clicked() {
                    app.tab_mut().ed.set_style_many(&ids, "linecolor", |s| s.line_color = Some(col));
                    ui.close_menu();
                }
                if i % 6 == 5 {
                    ui.end_row();
                }
            }
        });
        ui.add_space(4.0);
        ui.label(
            RichText::new("Select the central topic to colour every line.\nMore colours: Details panel, Branch lines.")
                .weak()
                .small(),
        );
    });
    if ui.button("Reset style").clicked() {
        app.tab_mut().ed.set_style_many(&ids, "reset", |s| *s = Default::default());
        ui.close_menu();
    }
}

fn toolbar_group(ui: &mut egui::Ui, add_contents: impl FnOnce(&mut egui::Ui)) {
    let fill = ui.visuals().faint_bg_color;
    let stroke = Stroke::new(1.0_f32, ui.visuals().widgets.noninteractive.bg_stroke.color.gamma_multiply(0.75));
    egui::Frame::none()
        .fill(fill)
        .stroke(stroke)
        .rounding(Rounding::same(7.0))
        .inner_margin(Margin::symmetric(3.0, 2.0))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 3.0;
                add_contents(ui);
            });
        });
}

fn toolbar(app: &mut App, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    let resolved = resolve_selected(app);
    let can_delete = app.tab().selected != app.tab().ed.root().id || app.tab().selection().len() > 1;
    let tb = app.top_bar.clone();
    let rounding = ui.visuals().widgets.inactive.rounding;

    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(6.0, 4.0);

        // 1. Navigation & View
        if tb.history || tb.view_modes || tb.fold_layers || tb.fit {
            toolbar_group(ui, |ui| {
                if tb.history {
                    let back = icons::icon_button(
                        ui,
                        Vec2::new(24.0, 22.0),
                        app.vault.can_back(),
                        false,
                        rounding,
                        |p, c, col| icons::paint_arrow_left(p, c, 10.5, col),
                    );
                    if back.on_hover_text("Back to previous map (Alt+Left)").clicked() {
                        app.navigate_back(&ctx);
                    }
                    let fwd = icons::icon_button(
                        ui,
                        Vec2::new(24.0, 22.0),
                        app.vault.can_forward(),
                        false,
                        rounding,
                        |p, c, col| icons::paint_arrow_right(p, c, 10.5, col),
                    );
                    if fwd.on_hover_text("Forward to next map (Alt+Right)").clicked() {
                        app.navigate_forward(&ctx);
                    }
                }
                if tb.history && tb.view_modes {
                    ui.add_space(3.0);
                }
                if tb.view_modes {
                    ui.selectable_value(&mut app.tab_mut().view, View::Map, "Map");
                    ui.selectable_value(&mut app.tab_mut().view, View::Both, "Split");
                    ui.selectable_value(&mut app.tab_mut().view, View::Outline, "Outline");
                }
                if (tb.history || tb.view_modes) && tb.fold_layers {
                    ui.add_space(3.0);
                }
                if tb.fold_layers {
                    let can_collapse = app.tab().ed.can_collapse_layer();
                    let can_expand = app.tab().ed.can_expand_layer();
                    if icons::icon_button(ui, Vec2::new(24.0, 22.0), can_collapse, false, rounding, |p, c, col| {
                        icons::paint_layers_collapse(p, c, 12.5, col);
                    })
                    .on_hover_text("Collapse outer layer")
                    .clicked()
                    {
                        app.collapse_layer();
                    }
                    if icons::icon_button(ui, Vec2::new(24.0, 22.0), can_expand, false, rounding, |p, c, col| {
                        icons::paint_layers_expand(p, c, 12.5, col);
                    })
                    .on_hover_text("Expand next layer")
                    .clicked()
                    {
                        app.expand_layer();
                    }
                }
                if (tb.history || tb.view_modes || tb.fold_layers) && tb.fit {
                    ui.add_space(3.0);
                }
                if tb.fit && ui.button("Fit").on_hover_text("Fit map (Ctrl+0)").clicked() {
                    app.tab_mut().fit_pending = true;
                }
            });
        }

        // 2. Topics & Structure (Add/Delete, Indent/Outdent, Move Up/Down)
        if tb.topic_actions || tb.indent_actions || tb.reorder_actions {
            let (can_up, can_down, can_indent, can_outdent) = app.move_action_availability();
            let sel = app.tab().selected.clone();
            toolbar_group(ui, |ui| {
                if tb.topic_actions {
                    if ui.button("+ Subtopic").on_hover_text("Add subtopic (Tab in Map)").clicked() {
                        keys::add_child(app);
                    }
                    if ui.button("+ Sibling").on_hover_text("Add sibling (Enter)").clicked() {
                        keys::add_sibling(app);
                    }
                    if ui
                        .add_enabled(can_delete, egui::Button::new("Delete"))
                        .on_hover_text("Delete selected topic(s) (Del)")
                        .clicked()
                    {
                        keys::delete(app);
                    }
                }
                if tb.topic_actions && (tb.indent_actions || tb.reorder_actions) {
                    ui.add_space(3.0);
                }
                if tb.indent_actions {
                    if icons::icon_button(ui, Vec2::new(24.0, 22.0), can_outdent, false, rounding, |p, c, col| {
                        icons::paint_outdent(p, c, 12.0, col);
                    })
                    .on_hover_text("Outdent (Shift+Tab in Outline)")
                    .clicked()
                    {
                        app.tab_mut().ed.outdent(&sel);
                    }
                    if icons::icon_button(ui, Vec2::new(24.0, 22.0), can_indent, false, rounding, |p, c, col| {
                        icons::paint_indent(p, c, 12.0, col);
                    })
                    .on_hover_text("Indent (Tab in Outline)")
                    .clicked()
                    {
                        app.tab_mut().ed.indent(&sel);
                    }
                }
                if tb.indent_actions && tb.reorder_actions {
                    ui.add_space(3.0);
                }
                if tb.reorder_actions {
                    if icons::icon_button(ui, Vec2::new(24.0, 22.0), can_up, false, rounding, |p, c, col| {
                        icons::paint_arrow_up(p, c, 11.0, col);
                    })
                    .on_hover_text("Move up (Alt+Up)")
                    .clicked()
                    {
                        app.tab_mut().ed.shift(&sel, -1);
                    }
                    if icons::icon_button(ui, Vec2::new(24.0, 22.0), can_down, false, rounding, |p, c, col| {
                        icons::paint_arrow_down(p, c, 11.0, col);
                    })
                    .on_hover_text("Move down (Alt+Down)")
                    .clicked()
                    {
                        app.tab_mut().ed.shift(&sel, 1);
                    }
                }
            });
        }

        // 3. History (Undo / Redo)
        if tb.undo_redo {
            toolbar_group(ui, |ui| {
                if ui
                    .add_enabled(app.tab().ed.can_undo(), egui::Button::new("Undo"))
                    .on_hover_text("Undo (Ctrl+Z)")
                    .clicked()
                {
                    app.undo(&ctx);
                }
                if ui
                    .add_enabled(app.tab().ed.can_redo(), egui::Button::new("Redo"))
                    .on_hover_text("Redo (Ctrl+Y)")
                    .clicked()
                {
                    app.redo(&ctx);
                }
            });
        }

        // 4. Text Formatting (Style, Size, Alignment)
        if tb.text_style || tb.text_size || tb.text_align {
            toolbar_group(ui, |ui| {
                if tb.text_style {
                    let fmt_buttons: [(RichText, bool, &'static str, FormatAction); 6] = [
                        (RichText::new("B").strong(), resolved.bold, "Bold (Ctrl+B)", FormatAction::Bold),
                        (RichText::new("I").italics(), resolved.italic, "Italic (Ctrl+I)", FormatAction::Italic),
                        (
                            RichText::new("U").underline(),
                            resolved.text_underline,
                            "Underline (Ctrl+U)",
                            FormatAction::Underline,
                        ),
                        (
                            RichText::new("S").strikethrough(),
                            resolved.strikethrough,
                            "Strikethrough (Ctrl+Shift+X)",
                            FormatAction::Strikethrough,
                        ),
                        (RichText::new("</>").monospace(), false, "Inline code (Ctrl+`)", FormatAction::Code),
                        (RichText::new("HL"), false, "Highlight (Ctrl+Shift+H)", FormatAction::Highlight),
                    ];
                    for (text, active, tip, action) in fmt_buttons {
                        let btn = egui::Button::new(text).selected(active).min_size(Vec2::new(24.0, 22.0));
                        if ui.add(btn).on_hover_text(tip).clicked() {
                            app.apply_format_action(&ctx, action);
                        }
                    }
                }
                if tb.text_style && tb.text_size {
                    ui.add_space(3.0);
                }
                if tb.text_size {
                    if ui
                        .add(egui::Button::new("A-").min_size(Vec2::new(24.0, 22.0)))
                        .on_hover_text("Decrease font size")
                        .clicked()
                    {
                        app.apply_format_action(&ctx, FormatAction::SizeDelta(-2));
                    }
                    if ui
                        .add(egui::Button::new("A+").min_size(Vec2::new(24.0, 22.0)))
                        .on_hover_text("Increase font size")
                        .clicked()
                    {
                        app.apply_format_action(&ctx, FormatAction::SizeDelta(2));
                    }
                }
                if (tb.text_style || tb.text_size) && tb.text_align {
                    ui.add_space(3.0);
                }
                if tb.text_align {
                    for (label, align, tip) in [
                        ("L", TextAlign::Left, "Align left"),
                        ("C", TextAlign::Center, "Align center"),
                        ("R", TextAlign::Right, "Align right"),
                    ] {
                        let btn = egui::Button::new(label)
                            .selected(resolved.text_align == align)
                            .min_size(Vec2::new(22.0, 22.0));
                        if ui.add(btn).on_hover_text(tip).clicked() {
                            app.apply_format_action(&ctx, FormatAction::Align(align));
                        }
                    }
                }
            });
        }

        // 5. Links
        if tb.link {
            toolbar_group(ui, |ui| {
                let link_open = app.vault.link_picker.is_some();
                if ui
                    .add(egui::Button::new("Link").selected(link_open))
                    .on_hover_text("Link selected topic to another map or URL (Ctrl+L — click again to close)")
                    .clicked()
                {
                    let sel = app.tab().selected.clone();
                    app.vault.toggle_link_picker(sel);
                }
            });
        }
    });
}

pub fn bottom_bar(app: &mut App, ctx: &egui::Context) {
    let border_col = ctx.style().visuals.widgets.noninteractive.bg_stroke.color;
    let frame = egui::Frame::side_top_panel(&ctx.style())
        .inner_margin(Margin::symmetric(6.0, 3.0))
        .stroke(Stroke::new(1.0_f32, border_col));

    // Timestamp any newly posted status message before measuring.
    let now = ctx.input(|i| i.time);
    if let Some((_, t)) = &mut app.status {
        if *t < 0.0 {
            *t = now;
        }
    }
    let active_status = app.status.as_ref().and_then(|(msg, t)| {
        if now - *t < 6.0 {
            ctx.request_repaint_after(std::time::Duration::from_millis(500));
            Some(msg.clone())
        } else {
            None
        }
    });
    if active_status.is_none() {
        app.status = None;
    }

    egui::TopBottomPanel::bottom("sheets").frame(frame).show(ctx, |ui| {
        let total_w = ui.available_width();
        let item_gap = ui.spacing().item_spacing.x;
        let row_h = TAB_HEIGHT;

        let zoom_text = format!("{:.0}%", app.tab().cam.zoom * 100.0);
        let sheet_count = app.tab().ed.doc.sheets.len();
        let active_sheet = app.tab().ed.active;
        let is_renaming = app.tab().renaming_sheet.is_some();
        let sheet_label = (sheet_count > 1).then(|| format!("Sheet {}/{sheet_count}", active_sheet + 1));

        let body_font = egui::TextStyle::Body.resolve(ui.style());
        let measure = |text: &str| ui.fonts(|f| f.layout_no_wrap(text.to_string(), body_font.clone(), Color32::WHITE).size().x);

        let zoom_w = measure(&zoom_text) + 4.0;
        let sheet_w = if is_renaming {
            118.0 + item_gap
        } else {
            sheet_label.as_deref().map_or(0.0, |s| measure(s) + 28.0 + item_gap)
        };
        let fixed_right_w = zoom_w + sheet_w;

        // Always keep enough horizontal budget for tabs so the right cluster never overlaps them.
        let min_tabs_w = (total_w * 0.50).max(160.0).min(total_w);
        let max_status_w = (total_w - fixed_right_w - min_tabs_w - item_gap * 2.0).max(0.0);
        let display_status = active_status.as_deref().filter(|_| max_status_w >= 48.0).map(|s| {
            let approx_chars = (max_status_w / 6.5).floor().max(8.0) as usize;
            (truncate_chars(s, approx_chars.min(48)), s.to_string())
        });
        let status_w = display_status
            .as_ref()
            .map_or(0.0, |(short, _)| measure(short).min(max_status_w) + item_gap + 4.0);

        let right_reserve = fixed_right_w + status_w;
        let left_w = (total_w - right_reserve - item_gap).max(80.0);

        let mut switch_to: Option<usize> = None;
        let mut close_tab: Option<usize> = None;
        let mut close_others: Option<usize> = None;
        let mut reopen_tab = false;
        let mut add_new_tab = false;
        let mut add_sheet_in: Option<usize> = None;
        let mut select_sheet: Option<usize> = None;
        let mut delete_sheet: Option<usize> = None;
        let mut start_rename_sheet: Option<(usize, String)> = None;

        ui.horizontal(|ui| {
            ui.allocate_ui_with_layout(Vec2::new(left_w, row_h), Layout::left_to_right(Align::Center), |ui| {
                let plus_size = Vec2::new(24.0, TAB_HEIGHT - 2.0);
                let scroll_max_w = (ui.available_width() - plus_size.x - item_gap).max(32.0);

                let tab_count = app.open_tabs.len();
                let can_reopen = !app.closed_tabs.is_empty();
                let accent = app.accent();
                let active_idx = app.active_tab;

                egui::ScrollArea::horizontal()
                    .id_salt("open_tabs_scroll")
                    .max_width(scroll_max_w)
                    .auto_shrink([true, false])
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 3.0;
                            let base_font = egui::TextStyle::Body.resolve(ui.style());
                            let active_font = omarchy::font_id(omarchy::UI_FONT_BODY, true, false, false);

                            for (i, tab) in app.open_tabs.iter().enumerate() {
                                let is_active = i == active_idx;
                                let is_dirty = tab.dirty();
                                let full_title = tab.tab_title();
                                let shown_title = truncate_chars(&full_title, MAX_TAB_TITLE_CHARS);
                                let font = if is_active { active_font.clone() } else { base_font.clone() };

                                let dot_w = if is_dirty {
                                    ui.fonts(|f| f.layout_no_wrap("• ".into(), font.clone(), Color32::WHITE).size().x)
                                } else {
                                    0.0
                                };
                                let title_w = ui
                                    .fonts(|f| f.layout_no_wrap(shown_title.clone(), font.clone(), Color32::WHITE).size().x);

                                let pad_left = 10.0;
                                let close_slot = 20.0;
                                let tab_w = (pad_left + dot_w + title_w + 6.0 + close_slot).clamp(68.0, 224.0);
                                let (rect, _) = ui.allocate_exact_size(Vec2::new(tab_w, TAB_HEIGHT), Sense::hover());

                                let close_rect = Rect::from_center_size(
                                    egui::pos2(rect.right() - 12.0, rect.center().y),
                                    Vec2::splat(16.0),
                                );
                                let tab_resp = ui.interact(rect, ui.id().with(("browser_tab", tab.id)), Sense::click());
                                let close_resp =
                                    ui.interact(close_rect, ui.id().with(("browser_tab_close", tab.id)), Sense::click());

                                let hovered = tab_resp.hovered() || close_resp.hovered();
                                let close_hovered = close_resp.hovered();

                                let rounding = Rounding { nw: 7.0, ne: 7.0, sw: 3.0, se: 3.0 };
                                let painter = ui.painter();

                                if is_active {
                                    let bg = ui.visuals().widgets.open.bg_fill;
                                    let stroke = ui.visuals().widgets.noninteractive.bg_stroke;
                                    painter.rect(rect, rounding, bg, stroke);
                                    let bar = Rect::from_min_max(
                                        egui::pos2(rect.left() + 6.0, rect.bottom() - 2.0),
                                        egui::pos2(rect.right() - 6.0, rect.bottom()),
                                    );
                                    painter.rect_filled(bar, Rounding::same(1.0), accent);
                                } else if hovered {
                                    painter.rect_filled(rect, rounding, ui.visuals().widgets.hovered.bg_fill);
                                } else {
                                    painter.rect_filled(rect, rounding, ui.visuals().faint_bg_color);
                                }

                                let text_col = if is_active {
                                    ui.visuals().strong_text_color()
                                } else if hovered {
                                    ui.visuals().text_color()
                                } else {
                                    ui.visuals().weak_text_color()
                                };

                                let text_clip = Rect::from_min_max(
                                    egui::pos2(rect.left() + pad_left, rect.top()),
                                    egui::pos2(close_rect.left() - 2.0, rect.bottom()),
                                );
                                let clipped = painter.with_clip_rect(text_clip);
                                let mut tx = rect.left() + pad_left;
                                if is_dirty {
                                    clipped.text(
                                        egui::pos2(tx, rect.center().y),
                                        egui::Align2::LEFT_CENTER,
                                        "•",
                                        font.clone(),
                                        accent,
                                    );
                                    tx += dot_w;
                                }
                                clipped.text(
                                    egui::pos2(tx, rect.center().y),
                                    egui::Align2::LEFT_CENTER,
                                    shown_title,
                                    font,
                                    text_col,
                                );

                                // Close `×` button: crisp on active/hovered tabs, subtle otherwise.
                                if close_hovered {
                                    painter.rect_filled(
                                        close_rect,
                                        Rounding::same(4.0),
                                        ui.visuals().widgets.active.bg_fill,
                                    );
                                }
                                let close_col = if close_hovered {
                                    ui.visuals().strong_text_color()
                                } else if is_active || hovered {
                                    ui.visuals().text_color().linear_multiply(0.85)
                                } else {
                                    ui.visuals().weak_text_color().linear_multiply(0.65)
                                };
                                painter.text(
                                    close_rect.center(),
                                    egui::Align2::CENTER_CENTER,
                                    "×",
                                    FontId::proportional(base_font.size + 1.0),
                                    close_col,
                                );

                                if close_resp.clicked() || tab_resp.middle_clicked() {
                                    close_tab = Some(i);
                                } else if tab_resp.clicked() {
                                    switch_to = Some(i);
                                }

                                let tooltip = match (&tab.path, is_dirty) {
                                    (Some(p), true) => format!("{} (unsaved)", p.display()),
                                    (Some(p), false) => p.display().to_string(),
                                    (None, true) => format!("{full_title} (unsaved)"),
                                    (None, false) => full_title,
                                };
                                let tab_resp = if close_hovered {
                                    close_resp.on_hover_text("Close tab (Ctrl+W)");
                                    tab_resp
                                } else {
                                    tab_resp.on_hover_text(tooltip)
                                };

                                tab_resp.context_menu(|ui| {
                                    if ui.button("New tab\tCtrl+T").clicked() {
                                        add_new_tab = true;
                                        ui.close_menu();
                                    }
                                    if ui.button("Close tab\tCtrl+W").clicked() {
                                        close_tab = Some(i);
                                        ui.close_menu();
                                    }
                                    if ui
                                        .add_enabled(tab_count > 1, egui::Button::new("Close other tabs"))
                                        .clicked()
                                    {
                                        close_others = Some(i);
                                        ui.close_menu();
                                    }
                                    if ui
                                        .add_enabled(can_reopen, egui::Button::new("Reopen closed tab\tCtrl+Shift+T"))
                                        .clicked()
                                    {
                                        reopen_tab = true;
                                        ui.close_menu();
                                    }
                                    ui.separator();
                                    if ui.button("Add sheet to this map").clicked() {
                                        add_sheet_in = Some(i);
                                        ui.close_menu();
                                    }
                                });
                            }
                        });
                    });

                let plus_btn = egui::Button::new("+").min_size(plus_size).rounding(Rounding::same(6.0));
                if ui.add(plus_btn).on_hover_text("New map tab (Ctrl+T)").clicked() {
                    add_new_tab = true;
                }
            });

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.weak(zoom_text);

                if is_renaming {
                    if let Some((_, buf)) = &mut app.tab_mut().renaming_sheet {
                        let r = ui.add(egui::TextEdit::singleline(buf).desired_width(110.0));
                        r.request_focus();
                        if r.lost_focus() {
                            let (idx, buf) = app.tab_mut().renaming_sheet.take().unwrap();
                            if !ui.input(|i| i.key_pressed(egui::Key::Escape)) && !buf.trim().is_empty() {
                                app.tab_mut().ed.rename_sheet(idx, buf.trim());
                            }
                        }
                    }
                } else if let Some(label) = sheet_label {
                    let font = egui::TextStyle::Button.resolve(ui.style());
                    let rounding = ui.visuals().widgets.inactive.rounding;
                    icons::dropdown_menu_button(ui, &label, font, 160.0, rounding, |ui| {
                        let n = app.tab().ed.doc.sheets.len();
                        let active = app.tab().ed.active;
                        for i in 0..n {
                            let title = app.tab().ed.doc.sheets[i].title.clone();
                            if ui.radio(active == i, &title).clicked() {
                                select_sheet = Some(i);
                                ui.close_menu();
                            }
                        }
                        ui.separator();
                        if ui.button("Rename current sheet…").clicked() {
                            let cur = app.tab().ed.doc.sheets[active].title.clone();
                            start_rename_sheet = Some((active, cur));
                            ui.close_menu();
                        }
                        if ui.button("Add sheet").clicked() {
                            add_sheet_in = Some(app.active_tab);
                            ui.close_menu();
                        }
                        if ui.add_enabled(n > 1, egui::Button::new("Delete current sheet")).clicked() {
                            delete_sheet = Some(active);
                            ui.close_menu();
                        }
                    })
                    .on_hover_text("Switch or manage sheets in this map");
                }

                if let Some((short, full)) = display_status {
                    ui.label(short).on_hover_text(full);
                }
            });
        });

        // Apply deferred tab and sheet actions after borrowing ends.
        if let Some(i) = switch_to {
            app.switch_tab(ctx, i);
        }
        if let Some(i) = close_tab {
            app.request_close_tab(ctx, i);
        }
        if let Some(i) = close_others {
            app.close_other_tabs(ctx, i);
        }
        if reopen_tab {
            app.reopen_closed_tab(ctx);
        }
        if add_new_tab {
            app.new_tab(ctx);
        }
        if let Some(i) = add_sheet_in {
            if i < app.open_tabs.len() {
                if i != app.active_tab {
                    app.switch_tab(ctx, i);
                }
                app.end_edit(ctx, true);
                let tab = app.tab_mut();
                tab.ed.add_sheet();
                tab.selected = tab.ed.root().id.clone();
                tab.fit_pending = true;
            }
        }
        if let Some(i) = select_sheet {
            if i != app.tab().ed.active {
                app.end_edit(ctx, true);
                let tab = app.tab_mut();
                tab.ed.select_sheet(i);
                tab.selected = tab.ed.root().id.clone();
                tab.fit_pending = true;
            }
        }
        if let Some(i) = delete_sheet {
            app.end_edit(ctx, true);
            let tab = app.tab_mut();
            tab.ed.delete_sheet(i);
            tab.selected = tab.ed.root().id.clone();
            tab.fit_pending = true;
        }
        if let Some((idx, title)) = start_rename_sheet {
            app.tab_mut().renaming_sheet = Some((idx, title));
        }
    });
}

fn help_window(app: &mut App, ctx: &egui::Context) {
    let mut open = app.show_help;
    egui::Window::new("Keyboard shortcuts").open(&mut open).resizable(false).show(ctx, |ui| {
        egui::Grid::new("keys").striped(true).show(ui, |ui| {
            for (k, what) in [
                ("Ctrl+T / Ctrl+N", "New map tab"),
                ("Ctrl+W", "Close tab"),
                ("Ctrl+Shift+T", "Reopen closed tab"),
                ("Ctrl+Tab / Ctrl+Shift+Tab", "Next / previous tab"),
                ("Ctrl+O", "Open map in a new tab"),
                ("Ctrl+,", "Open Preferences"),
                ("Ctrl+S / Ctrl+Shift+S", "Save / Save as"),
                ("Ctrl+B / Ctrl+I / Ctrl+U", "Bold / Italic / Underline"),
                ("Ctrl+Shift+X / Ctrl+` / Ctrl+Shift+H", "Strikethrough / Code / Highlight"),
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
                ("Ctrl+Shift+O", "Open folder as vault"),
                ("Ctrl+Shift+B", "Show / hide vault sidebar"),
                ("Ctrl+P", "Quick switcher (in vault)"),
                ("Ctrl+L", "Link selected topic to map or URL"),
                ("Ctrl+Enter / click link", "Open linked map or URL"),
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
