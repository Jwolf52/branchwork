//! Centralized Preferences window (`Edit ▸ Preferences…`, `Ctrl+,`).
//!
//! All global defaults that govern how Branchwork opens, looks, and initializes
//! new maps live here and persist automatically via `settings::Settings`.

use bw_core::model::{EdgeStyle, LayoutKind};
use bw_core::theme::{self, THEME_NAMES};
use eframe::egui::{self, Align, ComboBox, Frame, Layout, Margin, RichText, Rounding, Stroke, Vec2};

use crate::settings::{Settings, UiTheme};
use crate::{App, View};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum PrefsTab {
    #[default]
    General,
    NewMaps,
    Appearance,
    Toolbar,
}

impl PrefsTab {
    const ALL: [(PrefsTab, &'static str); 4] = [
        (PrefsTab::General, "General"),
        (PrefsTab::NewMaps, "New maps"),
        (PrefsTab::Appearance, "Appearance"),
        (PrefsTab::Toolbar, "Toolbar"),
    ];
}

fn layer_label(layers: Option<usize>) -> String {
    match layers {
        None => "All layers (expanded)".to_string(),
        Some(1) => "1 — Central topic only".to_string(),
        Some(2) => "2 — Central + main topics".to_string(),
        Some(3) => "3 — Central + 2 sublevels".to_string(),
        Some(n) => format!("{n} layers"),
    }
}

/// Renders a bordered, softly rounded section card matching desktop settings dialogs.
fn section_card(ui: &mut egui::Ui, title: &str, add_contents: impl FnOnce(&mut egui::Ui)) {
    let visuals = ui.visuals();
    let fill = visuals.faint_bg_color;
    let stroke = Stroke::new(1.0_f32, visuals.widgets.noninteractive.bg_stroke.color);

    Frame::none()
        .fill(fill)
        .stroke(stroke)
        .rounding(Rounding::same(8.0))
        .inner_margin(Margin::symmetric(16.0, 13.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(title).strong().size(13.5));
            ui.add_space(10.0);
            ui.spacing_mut().item_spacing.y = 8.0;
            add_contents(ui);
        });
}

/// Two-column form row with the label on the left and the control filling the right half.
fn setting_row(ui: &mut egui::Ui, label: &str, add_control: impl FnOnce(&mut egui::Ui, f32)) {
    let total_w = ui.available_width();
    let label_w = (total_w * 0.42).clamp(150.0, 260.0);
    let control_w = (total_w - label_w - 12.0).max(160.0);

    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(Vec2::new(label_w, 26.0), Layout::left_to_right(Align::Center), |ui| {
            ui.label(label);
        });
        ui.allocate_ui_with_layout(Vec2::new(control_w, 26.0), Layout::left_to_right(Align::Center), |ui| {
            add_control(ui, control_w);
        });
    });
}

/// Centered horizontal tab bar at the top of the Preferences dialog.
fn tab_bar(ui: &mut egui::Ui, current: &mut PrefsTab) {
    let visuals = ui.visuals();
    let accent = visuals.selection.bg_fill;
    let accent_text = visuals.selection.stroke.color;
    let inactive_fill = visuals.widgets.inactive.weak_bg_fill;
    let inactive_stroke = Stroke::new(1.0_f32, visuals.widgets.noninteractive.bg_stroke.color);

    let tab_h = 30.0;
    let tab_gap = 6.0;
    let count = PrefsTab::ALL.len() as f32;
    let tab_w = ((ui.available_width() - tab_gap * (count - 1.0)) / count).clamp(72.0, 108.0);
    let total_w = count * tab_w + (count - 1.0) * tab_gap;
    let pad_left = ((ui.available_width() - total_w) * 0.5).max(0.0);

    ui.horizontal(|ui| {
        ui.add_space(pad_left);
        ui.spacing_mut().item_spacing.x = tab_gap;
        for (tab, label) in PrefsTab::ALL {
            let active = *current == tab;
            let text = if active {
                RichText::new(label).strong().color(accent_text)
            } else {
                RichText::new(label)
            };
            let btn = egui::Button::new(text)
                .fill(if active { accent } else { inactive_fill })
                .stroke(if active {
                    Stroke::new(1.0_f32, accent)
                } else {
                    inactive_stroke
                })
                .rounding(Rounding::same(6.0))
                .min_size(Vec2::new(tab_w, tab_h));
            if ui.add(btn).clicked() {
                *current = tab;
            }
        }
    });
}

pub fn show(app: &mut App, ctx: &egui::Context) {
    if !app.show_preferences {
        return;
    }

    let mut open = app.show_preferences;
    let mut close_clicked = false;
    let mut reset_defaults = false;
    let mut apply_layers_now = false;
    let mut choose_vault = false;
    let mut clear_vault = false;

    let bounds = ctx.screen_rect().shrink(14.0);
    let max_w = bounds.width().max(260.0);
    let max_h = bounds.height().max(240.0);
    let target_w = 660.0_f32.min(max_w);
    let target_h = 520.0_f32.min(max_h);

    egui::Window::new("Preferences")
        .open(&mut open)
        .collapsible(false)
        .resizable(true)
        .constrain_to(bounds)
        .default_size(Vec2::new(target_w, target_h))
        .min_size(Vec2::new(360.0_f32.min(max_w), 280.0_f32.min(max_h)))
        .max_size(Vec2::new(max_w, max_h))
        .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
        .frame(
            Frame::window(&ctx.style())
                .rounding(Rounding::same(10.0))
                .inner_margin(Margin::symmetric(18.0, 14.0)),
        )
        .show(ctx, |ui| {
            // Keep the dialog generously sized while strictly fitting inside the app window.
            let chrome_w = 36.0;
            let chrome_h = 64.0;
            let inner_w = (target_w - chrome_w).max(220.0);
            let inner_h = (target_h - chrome_h).max(160.0);
            ui.set_min_width(inner_w.min(ui.available_width().max(220.0)));
            ui.set_max_height((max_h - chrome_h).max(160.0));

            // Top centered tab bar.
            tab_bar(ui, &mut app.prefs_tab);
            ui.add_space(12.0);

            // Scrollable body occupying the exact remaining height above the footer.
            let header_h = 42.0;
            let footer_h = 64.0;
            let body_h = (inner_h - header_h - footer_h).max(100.0);

            egui::ScrollArea::vertical()
                .id_salt("prefs_scroll")
                .min_scrolled_height(body_h)
                .max_height(body_h)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.spacing_mut().item_spacing.y = 14.0;
                    match app.prefs_tab {
                        PrefsTab::General => {
                            general_tab(app, ui, &mut apply_layers_now, &mut choose_vault, &mut clear_vault);
                        }
                        PrefsTab::NewMaps => new_maps_tab(app, ui),
                        PrefsTab::Appearance => appearance_tab(app, ctx, ui),
                        PrefsTab::Toolbar => toolbar_tab(app, ui),
                    }
                    ui.add_space(4.0);
                });

            ui.add_space(8.0);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new("Changes are saved automatically.").weak().small());
            });
            ui.add_space(6.0);

            ui.horizontal(|ui| {
                if ui
                    .add(
                        egui::Button::new("Reset to defaults")
                            .rounding(Rounding::same(6.0))
                            .min_size(Vec2::new(124.0, 28.0)),
                    )
                    .clicked()
                {
                    reset_defaults = true;
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .add(
                            egui::Button::new("Close")
                                .rounding(Rounding::same(6.0))
                                .min_size(Vec2::new(84.0, 28.0)),
                        )
                        .clicked()
                    {
                        close_clicked = true;
                    }
                });
            });
        });

    if apply_layers_now {
        let layers = app.default_map_layers;
        let save_fold = app.save_fold_state;
        let tab = app.tab_mut();
        tab.ed.doc.apply_max_visible_layers(layers);
        if save_fold {
            tab.ed.revision += 1;
        } else {
            tab.ed.view_revision += 1;
        }
        app.reconcile_visible_selection(Some(ctx));
        app.tab_mut().fit_pending = true;
    }
    if choose_vault {
        app.open_vault_dialog(ctx);
    }
    if clear_vault {
        app.vault.close_vault();
        app.show_vault_panel = false;
    }
    if reset_defaults {
        let def = Settings::default();
        app.set_ui_theme(ctx, def.theme);
        app.default_inspector_open = def.inspector_open;
        app.default_vault_panel_open = def.vault_panel_open;
        app.save_fold_state = def.save_fold_state;
        app.default_map_layers = def.default_map_layers;
        app.default_view = def.default_view;
        app.auto_fit_on_open = def.auto_fit_on_open;
        app.default_layout = def.default_layout;
        app.default_map_theme = def.default_map_theme;
        app.default_edge_style = def.default_edge_style;
        app.top_bar = def.top_bar;
        app.set_status(ctx, "Preferences reset to defaults");
    }

    app.show_preferences = open && !close_clicked;
}

fn general_tab(
    app: &mut App,
    ui: &mut egui::Ui,
    apply_layers_now: &mut bool,
    choose_vault: &mut bool,
    clear_vault: &mut bool,
) {
    section_card(ui, "Map Depth & Folding", |ui| {
        setting_row(ui, "Default map depth", |ui, control_w| {
            let btn_w = 26.0;
            let combo_w = (control_w - btn_w * 2.0 - 12.0).max(120.0);
            ComboBox::from_id_salt("prefs_default_layers")
                .selected_text(layer_label(app.default_map_layers))
                .width(combo_w)
                .show_ui(ui, |ui| {
                    if ui
                        .selectable_label(app.default_map_layers.is_none(), layer_label(None))
                        .clicked()
                    {
                        app.default_map_layers = None;
                    }
                    for n in 1..=10 {
                        if ui
                            .selectable_label(app.default_map_layers == Some(n), layer_label(Some(n)))
                            .clicked()
                        {
                            app.default_map_layers = Some(n);
                        }
                    }
                });

            let can_dec = !matches!(app.default_map_layers, Some(1));
            if ui
                .add_enabled(
                    can_dec,
                    egui::Button::new("−")
                        .rounding(Rounding::same(5.0))
                        .min_size(Vec2::new(btn_w, 24.0)),
                )
                .on_hover_text("One fewer visible layer")
                .clicked()
            {
                app.default_map_layers = match app.default_map_layers {
                    None => Some(3),
                    Some(n) => Some(n.saturating_sub(1).max(1)),
                };
            }
            let can_inc = app.default_map_layers.is_some();
            if ui
                .add_enabled(
                    can_inc,
                    egui::Button::new("+")
                        .rounding(Rounding::same(5.0))
                        .min_size(Vec2::new(btn_w, 24.0)),
                )
                .on_hover_text("One more visible layer")
                .clicked()
            {
                app.default_map_layers = match app.default_map_layers {
                    Some(n) if n >= 10 => None,
                    Some(n) => Some(n + 1),
                    None => None,
                };
            }
        });

        ui.label(
            RichText::new("1 = central topic only, 2 = central + main topics, and so on.")
                .weak()
                .small(),
        );

        ui.add_space(2.0);
        if ui
            .add(
                egui::Button::new("Apply depth to current map")
                    .rounding(Rounding::same(6.0))
                    .min_size(Vec2::new(ui.available_width(), 28.0)),
            )
            .clicked()
        {
            *apply_layers_now = true;
        }

        ui.add_space(2.0);
        ui.checkbox(&mut app.save_fold_state, "Save collapsed branch state in files");
        ui.label(
            RichText::new("When off, files do not store fold state and open to your default map depth above.")
                .weak()
                .small(),
        );
    });

    section_card(ui, "Opening Maps", |ui| {
        setting_row(ui, "Default view", |ui, control_w| {
            let label = match app.default_view {
                View::Map => "Map",
                View::Both => "Split (Map + Outline)",
                View::Outline => "Outline",
            };
            ComboBox::from_id_salt("prefs_default_view")
                .selected_text(label)
                .width(control_w)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut app.default_view, View::Map, "Map");
                    ui.selectable_value(&mut app.default_view, View::Both, "Split (Map + Outline)");
                    ui.selectable_value(&mut app.default_view, View::Outline, "Outline");
                });
        });

        ui.checkbox(&mut app.auto_fit_on_open, "Auto-fit map to window when opened");
    });

    section_card(ui, "Vault", |ui| {
        if let Some(root) = app.vault.root() {
            ui.label(RichText::new(root.display().to_string()).weak().small());
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                if ui
                    .add(
                        egui::Button::new("Change vault…")
                            .rounding(Rounding::same(6.0))
                            .min_size(Vec2::new(120.0, 26.0)),
                    )
                    .clicked()
                {
                    *choose_vault = true;
                }
                if ui
                    .add(
                        egui::Button::new("Clear (vaultless)")
                            .rounding(Rounding::same(6.0))
                            .min_size(Vec2::new(128.0, 26.0)),
                    )
                    .clicked()
                {
                    *clear_vault = true;
                }
            });
        } else {
            ui.label(
                RichText::new("None — vaultless mode (open and save standalone maps anywhere).")
                    .weak()
                    .small(),
            );
            ui.add_space(2.0);
            if ui
                .add(
                    egui::Button::new("Choose default vault folder…")
                        .rounding(Rounding::same(6.0))
                        .min_size(Vec2::new(ui.available_width(), 28.0)),
                )
                .clicked()
            {
                *choose_vault = true;
            }
        }
    });
}

fn new_maps_tab(app: &mut App, ui: &mut egui::Ui) {
    section_card(ui, "New Map Defaults", |ui| {
        ui.label(
            RichText::new("Applied automatically to newly created maps and blank sheets.")
                .weak()
                .small(),
        );
        ui.add_space(2.0);

        setting_row(ui, "Default layout", |ui, control_w| {
            ComboBox::from_id_salt("prefs_default_layout")
                .selected_text(app.default_layout.label())
                .width(control_w)
                .show_ui(ui, |ui| {
                    for l in LayoutKind::ALL {
                        ui.selectable_value(&mut app.default_layout, l, l.label());
                    }
                });
        });

        setting_row(ui, "Default map theme", |ui, control_w| {
            ComboBox::from_id_salt("prefs_default_map_theme")
                .selected_text(theme::display_label(&app.default_map_theme))
                .width(control_w)
                .show_ui(ui, |ui| {
                    for &name in THEME_NAMES {
                        let selected = app.default_map_theme.eq_ignore_ascii_case(name);
                        if ui.selectable_label(selected, theme::display_label(name)).clicked() {
                            app.default_map_theme = name.to_string();
                        }
                    }
                });
        });

        setting_row(ui, "Default line style", |ui, control_w| {
            ComboBox::from_id_salt("prefs_default_edge_style")
                .selected_text(app.default_edge_style.label())
                .width(control_w)
                .show_ui(ui, |ui| {
                    for e in EdgeStyle::ALL {
                        ui.selectable_value(&mut app.default_edge_style, e, e.label());
                    }
                });
        });
    });
}

fn appearance_tab(app: &mut App, ctx: &egui::Context, ui: &mut egui::Ui) {
    section_card(ui, "User Interface", |ui| {
        setting_row(ui, "Theme", |ui, control_w| {
            let label = match app.ui_theme {
                UiTheme::System => "Follow System",
                UiTheme::Light => "Light",
                UiTheme::Dark => "Dark",
            };
            ComboBox::from_id_salt("prefs_ui_theme")
                .selected_text(label)
                .width(control_w)
                .show_ui(ui, |ui| {
                    for (t, text) in [
                        (UiTheme::System, "Follow System"),
                        (UiTheme::Light, "Light"),
                        (UiTheme::Dark, "Dark"),
                    ] {
                        if ui.selectable_label(app.ui_theme == t, text).clicked() {
                            app.set_ui_theme(ctx, t);
                        }
                    }
                });
        });

        ui.label(
            RichText::new("Also available from the quick switcher in the top-right corner.")
                .weak()
                .small(),
        );
        ui.checkbox(&mut app.top_bar.theme_button, "Show theme switcher in top right");
    });

    section_card(ui, "Startup Panels", |ui| {
        ui.checkbox(&mut app.default_inspector_open, "Show Details panel on startup");
        ui.checkbox(&mut app.default_vault_panel_open, "Show Vault sidebar on startup");
    });
}

fn toolbar_tab(app: &mut App, ui: &mut egui::Ui) {
    section_card(ui, "Toolbar", |ui| {
        ui.checkbox(&mut app.top_bar.show_toolbar, "Show top toolbar");
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if ui
                .add(
                    egui::Button::new("Show all groups")
                        .rounding(Rounding::same(6.0))
                        .min_size(Vec2::new(124.0, 26.0)),
                )
                .clicked()
            {
                app.top_bar.set_all(true);
            }
            if ui
                .add(
                    egui::Button::new("Hide toolbar")
                        .rounding(Rounding::same(6.0))
                        .min_size(Vec2::new(108.0, 26.0)),
                )
                .clicked()
            {
                app.top_bar.show_toolbar = false;
            }
        });
    });

    section_card(ui, "Navigation & Structure", |ui| {
        ui.columns(2, |cols| {
            cols[0].spacing_mut().item_spacing.y = 7.0;
            cols[0].label(RichText::new("Navigation").weak().small());
            cols[0].checkbox(&mut app.top_bar.history, "Back / Forward");
            cols[0].checkbox(&mut app.top_bar.view_modes, "View modes (Map / Split / Outline)");
            cols[0].checkbox(&mut app.top_bar.fold_layers, "Layer expand / collapse (− / +)");
            cols[0].checkbox(&mut app.top_bar.fit, "Fit map");

            cols[1].spacing_mut().item_spacing.y = 7.0;
            cols[1].label(RichText::new("Topics & history").weak().small());
            cols[1].checkbox(&mut app.top_bar.topic_actions, "Topic buttons (+ Sub, + Sib, Delete)");
            cols[1].checkbox(&mut app.top_bar.indent_actions, "Indent / Outdent");
            cols[1].checkbox(&mut app.top_bar.reorder_actions, "Move up / down");
            cols[1].checkbox(&mut app.top_bar.undo_redo, "Undo / Redo");
        });
    });

    section_card(ui, "Formatting & Extras", |ui| {
        ui.columns(2, |cols| {
            cols[0].spacing_mut().item_spacing.y = 7.0;
            cols[0].label(RichText::new("Text formatting").weak().small());
            cols[0].checkbox(&mut app.top_bar.text_style, "Style (B, I, U, S, Code, HL)");
            cols[0].checkbox(&mut app.top_bar.text_size, "Font size (A-, A+)");
            cols[0].checkbox(&mut app.top_bar.text_align, "Alignment (L, C, R)");

            cols[1].spacing_mut().item_spacing.y = 7.0;
            cols[1].label(RichText::new("Links & appearance").weak().small());
            cols[1].checkbox(&mut app.top_bar.link, "Link");
            cols[1].checkbox(&mut app.top_bar.theme_button, "Theme switcher (top right)");
        });
    });
}
