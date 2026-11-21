//! Branchwork desktop app.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod canvas;
mod files;
mod inspector;
mod keys;
mod menus;
mod outline;
mod settings;

use std::path::PathBuf;
use std::sync::Arc;

use bw_core::model::{Color, Topic, TopicId};
use bw_core::Editor;
use eframe::egui::{self, Color32, ThemePreference, Vec2};

use settings::Settings;

/// Window and taskbar icon (made by `cargo run -p bw-core --example make_icon`).
fn icon() -> egui::IconData {
    egui::IconData { rgba: include_bytes!("../../../assets/icon-128.rgba").to_vec(), width: 128, height: 128 }
}

fn main() -> eframe::Result<()> {
    let start_file = std::env::args_os().nth(1).map(PathBuf::from);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Branchwork")
            .with_app_id("branchwork")
            .with_icon(Arc::new(icon()))
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([640.0, 400.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Branchwork",
        options,
        Box::new(move |cc| {
            let settings = Settings::load();
            cc.egui_ctx.set_theme(settings.theme);
            let mut app = App {
                ui_theme: settings.theme,
                show_inspector: settings.inspector_open,
                saved_settings: settings,
                ..App::default()
            };
            if let Some(p) = start_file {
                app.open_file(p);
            }
            Ok(Box::new(app))
        }),
    )
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum View {
    Map,
    Outline,
    Both,
}

/// Which panel keyboard shortcuts act on.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Area {
    Map,
    Outline,
}

#[derive(Clone, Copy, Debug)]
pub struct Camera {
    /// Screen offset of the map origin from the canvas centre.
    pub offset: Vec2,
    pub zoom: f32,
}

pub struct EditState {
    pub id: TopicId,
    pub buf: String,
    pub original: String,
    pub area: Area,
    pub first_frame: bool,
    pub select_all: bool,
}

pub struct TopicDrag {
    pub id: TopicId,
    pub pos: egui::Pos2,
}

/// Something that would throw away unsaved changes, waiting for confirmation.
#[derive(Clone, Debug)]
pub enum Pending {
    New,
    Open,
    OpenPath(PathBuf),
    Quit,
}

pub struct App {
    pub ed: Editor,
    pub path: Option<PathBuf>,
    /// Name of the file a map was imported from, for the default save name.
    pub import_name: Option<String>,
    pub saved_rev: u64,
    /// The main selected topic (edited by the inspector's text fields,
    /// moved by the arrow keys).
    pub selected: TopicId,
    /// When several topics are selected: all of them, including `selected`.
    /// Empty when only `selected` is.
    pub multi: Vec<TopicId>,
    /// Screen point where a selection box drag started.
    pub marquee: Option<egui::Pos2>,
    /// Dragging the central topic pans the map.
    pub pan_drag: bool,
    pub ui_theme: ThemePreference,
    pub saved_settings: Settings,
    pub editing: Option<EditState>,
    pub view: View,
    pub area: Area,
    pub cam: Camera,
    pub fit_pending: bool,
    pub auto_fit: bool,
    pub last_canvas: Vec2,
    pub reveal_map: bool,
    pub reveal_outline: bool,
    /// Editor revision the canvas last drew; a change means "show the selection".
    pub map_rev: u64,
    pub topic_drag: Option<TopicDrag>,
    pub clipboard: Option<Topic>,
    pub show_inspector: bool,
    pub status: Option<(String, f64)>,
    pub error: Option<String>,
    pub pending: Option<Pending>,
    pub allow_close: bool,
    pub renaming_sheet: Option<(usize, String)>,
    /// Tab presses taken out of egui's input (egui would move focus with them).
    pub tabs: Vec<egui::Modifiers>,
    /// Tab pressed while editing a title.
    pub edit_tab: Option<egui::Modifiers>,
    pub text_focus: bool,
    pub show_help: bool,
    pub inspector: inspector::Buffers,
    pub last_title: String,
}

impl Default for App {
    fn default() -> Self {
        let ed = Editor::default();
        let selected = ed.root().id.clone();
        Self {
            saved_rev: ed.revision,
            ed,
            path: None,
            import_name: None,
            selected,
            multi: Vec::new(),
            marquee: None,
            pan_drag: false,
            ui_theme: ThemePreference::System,
            saved_settings: Settings::default(),
            editing: None,
            view: View::Map,
            area: Area::Map,
            cam: Camera { offset: Vec2::ZERO, zoom: 1.0 },
            fit_pending: true,
            auto_fit: true,
            last_canvas: Vec2::ZERO,
            reveal_map: false,
            reveal_outline: false,
            map_rev: 0,
            topic_drag: None,
            clipboard: None,
            show_inspector: true,
            status: None,
            error: None,
            pending: None,
            allow_close: false,
            renaming_sheet: None,
            tabs: Vec::new(),
            edit_tab: None,
            text_focus: false,
            show_help: false,
            inspector: Default::default(),
            last_title: String::new(),
        }
    }
}

pub fn c32(c: Color) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r, c.g, c.b, c.a)
}

pub fn from_c32(c: Color32) -> Color {
    let [r, g, b, a] = c.to_srgba_unmultiplied();
    Color { r, g, b, a }
}

pub const ACCENT: Color32 = Color32::from_rgb(0x2f, 0x7d, 0xf6);
pub const TITLE_EDIT_ID: &str = "bw-title-edit";

impl App {
    pub fn dirty(&self) -> bool {
        self.ed.revision != self.saved_rev
    }

    pub fn select(&mut self, id: TopicId) {
        if self.selected != id {
            self.ed.break_coalescing();
        }
        self.selected = id;
        self.multi.clear();
        self.reveal_map = true;
        self.reveal_outline = true;
    }

    /// Every selected topic (at least one).
    pub fn selection(&self) -> Vec<TopicId> {
        if self.multi.is_empty() {
            vec![self.selected.clone()]
        } else {
            self.multi.clone()
        }
    }

    pub fn is_selected(&self, id: &str) -> bool {
        self.selected == id || self.multi.iter().any(|m| m == id)
    }

    /// Ctrl+click: adds a topic to the selection, or takes it out.
    pub fn toggle_select(&mut self, id: TopicId) {
        self.ed.break_coalescing();
        if self.multi.is_empty() {
            self.multi.push(self.selected.clone());
        }
        if let Some(i) = self.multi.iter().position(|m| *m == id) {
            if self.multi.len() > 1 {
                self.multi.remove(i);
                if self.selected == id {
                    self.selected = self.multi.last().unwrap().clone();
                }
            }
        } else {
            self.multi.push(id.clone());
            self.selected = id;
        }
        if self.multi.len() == 1 {
            self.multi.clear();
        }
    }

    /// Selects a set of topics (a selection box, Select all). With `add`,
    /// keeps what was already selected.
    pub fn select_many(&mut self, ids: Vec<TopicId>, add: bool) {
        self.ed.break_coalescing();
        let mut all = if add { self.selection() } else { Vec::new() };
        for id in ids {
            if !all.contains(&id) {
                all.push(id);
            }
        }
        let Some(last) = all.last().cloned() else { return };
        self.selected = last;
        self.multi = if all.len() > 1 { all } else { Vec::new() };
    }

    pub fn set_status(&mut self, ctx: &egui::Context, msg: impl Into<String>) {
        self.status = Some((msg.into(), ctx.input(|i| i.time)));
    }

    /// Start editing a topic's title. `initial` replaces the title (typing
    /// straight onto a topic); `None` keeps it and selects it all.
    pub fn begin_edit(&mut self, id: TopicId, area: Area, initial: Option<String>) {
        let Some(t) = self.ed.topic(&id) else { return };
        let original = t.title.clone();
        let (buf, select_all) = match initial {
            Some(s) => (s, false),
            None => (original.clone(), true),
        };
        self.select(id.clone());
        if buf != original {
            self.ed.set_title(&id, &buf);
        }
        self.area = area;
        self.editing = Some(EditState { id, buf, original, area, first_frame: true, select_all });
    }

    pub fn end_edit(&mut self, ctx: &egui::Context, keep: bool) {
        let Some(e) = self.editing.take() else { return };
        if !keep {
            self.ed.set_title(&e.id, &e.original);
        }
        self.ed.break_coalescing();
        ctx.memory_mut(|m| m.surrender_focus(egui::Id::new(TITLE_EDIT_ID)));
        self.text_focus = false;
    }

    /// Keeps the selection pointing at a topic that exists (after undo, etc.).
    fn fix_selection(&mut self) {
        if !self.multi.is_empty() {
            let ed = &self.ed;
            self.multi.retain(|id| ed.topic(id).is_some());
            if self.multi.len() <= 1 {
                self.multi.clear();
            } else if !self.multi.contains(&self.selected) {
                self.selected = self.multi.last().unwrap().clone();
            }
        }
        if self.ed.topic(&self.selected).is_none() {
            self.selected = self.ed.root().id.clone();
        }
        if let Some(e) = &self.editing {
            if self.ed.topic(&e.id).is_none() {
                self.editing = None;
            }
        }
    }

    pub fn undo(&mut self, ctx: &egui::Context) {
        self.end_edit(ctx, true);
        if !self.ed.undo() {
            self.set_status(ctx, "Nothing to undo");
        }
        self.fix_selection();
    }

    pub fn redo(&mut self, ctx: &egui::Context) {
        self.end_edit(ctx, true);
        if !self.ed.redo() {
            self.set_status(ctx, "Nothing to redo");
        }
        self.fix_selection();
    }

    fn update_title(&mut self, ctx: &egui::Context) {
        let name = self
            .path
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().to_string())
            .or_else(|| self.import_name.as_ref().map(|n| format!("{n} (imported)")))
            .unwrap_or_else(|| "Untitled".into());
        let title = format!("{}{name} — Branchwork", if self.dirty() { "• " } else { "" });
        if title != self.last_title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.last_title = title;
        }
    }

    /// Light, dark, or follow the system, for the menus and panels.
    pub fn set_ui_theme(&mut self, ctx: &egui::Context, theme: ThemePreference) {
        self.ui_theme = theme;
        ctx.set_theme(theme);
    }

    fn save_settings_if_changed(&mut self, _ctx: &egui::Context) {
        let now = Settings { theme: self.ui_theme, inspector_open: self.show_inspector };
        if now != self.saved_settings {
            now.save();
            self.saved_settings = now;
        }
    }

    fn modals(&mut self, ctx: &egui::Context) {
        if let Some(err) = self.error.clone() {
            egui::Window::new("Something went wrong")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    ui.label(err);
                    ui.add_space(8.0);
                    if ui.button("OK").clicked() {
                        self.error = None;
                    }
                });
        }
        if let Some(p) = self.pending.clone() {
            egui::Window::new("Unsaved changes")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    ui.label("This map has changes that are not saved.");
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.button("Save").clicked() {
                            self.pending = None;
                            if self.save(ctx) {
                                self.run_pending(ctx, p.clone());
                            }
                        }
                        if ui.button("Don't save").clicked() {
                            self.pending = None;
                            self.run_pending(ctx, p.clone());
                        }
                        if ui.button("Cancel").clicked() {
                            self.pending = None;
                        }
                    });
                });
        }
    }

    /// Runs an action now if there are no unsaved changes, otherwise asks first.
    pub fn guard(&mut self, ctx: &egui::Context, action: Pending) {
        if self.dirty() {
            self.pending = Some(action);
        } else {
            self.run_pending(ctx, action);
        }
    }

    fn run_pending(&mut self, ctx: &egui::Context, action: Pending) {
        match action {
            Pending::New => self.new_doc(),
            Pending::Open => self.open_dialog(),
            Pending::OpenPath(p) => self.open_file(p),
            Pending::Quit => {
                self.allow_close = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }
}

impl eframe::App for App {
    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw: &mut egui::RawInput) {
        // When no text field has focus, Tab means "add child" / "indent", so
        // take it away from egui before it moves keyboard focus.
        // While a title is being edited, Tab commits it and then acts as usual.
        // In other text fields (notes, labels) Tab is left alone.
        let editing = self.editing.is_some();
        if self.text_focus && !editing {
            return;
        }
        raw.events.retain(|e| match e {
            egui::Event::Key { key: egui::Key::Tab, pressed, modifiers, .. } => {
                if *pressed {
                    if editing {
                        self.edit_tab = Some(*modifiers);
                    } else {
                        self.tabs.push(*modifiers);
                    }
                }
                false
            }
            _ => true,
        });
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if ctx.input(|i| i.viewport().close_requested()) && !self.allow_close && self.dirty() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.pending = Some(Pending::Quit);
        }
        if let Some(path) = ctx.input(|i| i.raw.dropped_files.first().and_then(|f| f.path.clone())) {
            self.guard(ctx, Pending::OpenPath(path));
        }

        self.fix_selection();
        if self.pending.is_none() && self.error.is_none() {
            keys::handle(self, ctx);
        }
        self.tabs.clear();
        self.fix_selection();

        menus::top_bar(self, ctx);
        menus::bottom_bar(self, ctx);
        if self.show_inspector {
            egui::SidePanel::right("inspector").resizable(true).default_width(270.0).show(ctx, |ui| {
                inspector::show(self, ui);
            });
        } else {
            // Collapsed: a thin strip with a button to bring the panel back.
            egui::SidePanel::right("inspector_closed").resizable(false).exact_width(30.0).show(ctx, |ui| {
                ui.add_space(4.0);
                if ui.button("«").on_hover_text("Show the topic and sheet panel").clicked() {
                    self.show_inspector = true;
                }
            });
        }
        match self.view {
            View::Map => canvas::central(self, ctx),
            View::Outline => {
                egui::CentralPanel::default().show(ctx, |ui| outline::show(self, ui));
            }
            View::Both => {
                egui::SidePanel::left("outline").resizable(true).default_width(300.0).show(ctx, |ui| {
                    outline::show(self, ui);
                });
                canvas::central(self, ctx);
            }
        }
        self.modals(ctx);
        self.update_title(ctx);
        self.save_settings_if_changed(ctx);
        self.text_focus = ctx.wants_keyboard_input();
    }
}
