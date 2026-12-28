//! Branchwork desktop app.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod canvas;
mod files;
mod icons;
mod inspector;
mod keys;
mod mcp;
mod menus;
mod omarchy;
mod outline;
mod pinch;
mod preferences;
mod settings;
mod tabs;
mod vault_panel;

use std::path::PathBuf;
use std::sync::Arc;

use bw_core::model::{Color, EdgeStyle, LayoutKind, TextAlign, Topic, TopicId};
use bw_core::richtext::toggle_wrap_marker;
use bw_core::theme::{self, OmarchyPalette};
use bw_core::vault::{self, LinkTarget};
use eframe::egui::{self, Color32, Vec2};

use settings::{Settings, UiTheme};
use tabs::{ClosedTab, MapTab};
use vault_panel::VaultPrompt;

/// Window and taskbar icon (made by `cargo run -p bw-core --example make_icon`).
fn icon() -> egui::IconData {
    egui::IconData { rgba: include_bytes!("../../../assets/icon-128.rgba").to_vec(), width: 128, height: 128 }
}

fn main() -> eframe::Result<()> {
    // `branchwork mcp`: the MCP server an agent runs (see src/mcp.rs).
    if std::env::args_os().nth(1).is_some_and(|a| a == "mcp") {
        mcp::run_bridge();
        return Ok(());
    }
    // `branchwork sync-icon`: update the desktop launcher icon from the active Omarchy theme.
    if std::env::args_os().nth(1).is_some_and(|a| a == "sync-icon") {
        let palette = OmarchyPalette::load_from_system();
        let effective = omarchy::icon_palette(UiTheme::System, &palette);
        if let Err(e) = omarchy::sync_desktop_icon(&effective) {
            eprintln!("branchwork sync-icon: {e}");
            std::process::exit(1);
        }
        return Ok(());
    }
    let start_file = std::env::args_os().nth(1).map(PathBuf::from);
    let boot_settings = Settings::load();
    let boot_palette = OmarchyPalette::load_from_system();
    let boot_icon = omarchy::icon_data_for_theme(boot_settings.theme, &boot_palette).unwrap_or_else(icon);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Branchwork")
            .with_app_id("branchwork")
            .with_icon(Arc::new(boot_icon))
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([640.0, 400.0]),
        // With vsync on, a buffer swap on Wayland waits for the compositor's
        // frame callback, which never arrives while the window is on a hidden
        // workspace. The event loop then stalls and the compositor reports
        // "not responding". egui only repaints on demand, so vsync buys nothing.
        vsync: false,
        ..Default::default()
    };
    eframe::run_native(
        "Branchwork",
        options,
        Box::new(move |cc| {
            omarchy::setup_fonts(&cc.egui_ctx);
            let settings = Settings::load();
            let (omarchy_palette, omarchy_watcher) = omarchy::OmarchyWatcher::start(&cc.egui_ctx);
            omarchy::apply_style(&cc.egui_ctx, settings.theme, &omarchy_palette);

            // Vaultless by default: only reopen a vault explicitly remembered in settings.txt.
            let mut vault_state = vault_panel::VaultState::default();
            if let Some(v) = settings.vault.clone().filter(|p| p.is_dir()) {
                vault_state.open_vault(v);
            }

            let mut app = App {
                ui_theme: settings.theme,
                omarchy: omarchy_palette,
                omarchy_watcher: Some(omarchy_watcher),
                show_inspector: settings.inspector_open,
                show_vault_panel: settings.vault_panel_open,
                default_inspector_open: settings.inspector_open,
                default_vault_panel_open: settings.vault_panel_open,
                save_fold_state: settings.save_fold_state,
                default_map_layers: settings.default_map_layers,
                default_view: settings.default_view,
                auto_fit_on_open: settings.auto_fit_on_open,
                default_layout: settings.default_layout,
                default_map_theme: settings.default_map_theme.clone(),
                default_edge_style: settings.default_edge_style,
                top_bar: settings.top_bar.clone(),
                vault: vault_state,
                saved_settings: settings,
                pinch: pinch::Pinch::start(cc),
                mcp: mcp::Server::start(&cc.egui_ctx),
                ..App::default()
            };
            {
                let mut doc = bw_core::model::Document::default();
                app.apply_new_map_defaults(&mut doc);
                let (default_view, auto_fit) = (app.default_view, app.auto_fit_on_open);
                let tab = app.tab_mut();
                tab.ed.load(doc);
                tab.saved_rev = tab.ed.revision;
                tab.view = default_view;
                tab.auto_fit = auto_fit;
                tab.selected = tab.ed.root().id.clone();
            }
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

/// Formatting actions triggered from menus, toolbar buttons, or keyboard shortcuts.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FormatAction {
    Bold,
    Italic,
    Underline,
    Strikethrough,
    Code,
    Highlight,
    Align(TextAlign),
    SizeDelta(i8),
}

/// Tracks which text surface last received focus for contextual formatting.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum TextTarget {
    #[default]
    None,
    Title,
    Notes,
}

pub struct EditState {
    pub id: TopicId,
    pub buf: String,
    pub original: String,
    pub area: Area,
    pub first_frame: bool,
    pub select_all: bool,
    /// When set, the title editor reclaims focus and restores this char range.
    pub refocus_cursor: Option<(usize, usize)>,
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
    OpenPath { path: PathBuf, heading: Option<String> },
    HistoryMove { delta: isize },
    CloseTab(usize),
    Quit,
}

pub struct App {
    pub open_tabs: Vec<MapTab>,
    pub active_tab: usize,
    pub closed_tabs: Vec<ClosedTab>,
    pub next_tab_id: u64,
    /// `Ctrl+Tab` (+1) / `Ctrl+Shift+Tab` (-1) presses intercepted in `raw_input_hook`.
    pub tab_nav: Vec<isize>,
    /// Tabs the user chose "Don't save" for during a multi-tab quit prompt.
    pub skip_dirty_on_quit: Vec<u64>,
    /// Screen point where a selection box drag started.
    pub marquee: Option<egui::Pos2>,
    /// Dragging the central topic pans the map.
    pub pan_drag: bool,
    pub ui_theme: UiTheme,
    /// Live Omarchy desktop palette & Hyprland rounding.
    pub omarchy: OmarchyPalette,
    pub omarchy_watcher: Option<omarchy::OmarchyWatcher>,
    /// Touchpad pinch listener (Wayland only).
    pub pinch: Option<pinch::Pinch>,
    pub saved_settings: Settings,
    pub editing: Option<EditState>,
    pub last_edit_cursor: Option<(usize, usize)>,
    pub notes_cursor: Option<(usize, usize)>,
    pub last_text_target: TextTarget,
    pub last_canvas: Vec2,
    pub topic_drag: Option<TopicDrag>,
    pub outline_drag: Option<TopicDrag>,
    pub clipboard: Option<Topic>,
    pub show_inspector: bool,
    pub show_vault_panel: bool,
    pub default_inspector_open: bool,
    pub default_vault_panel_open: bool,
    pub save_fold_state: bool,
    pub default_map_layers: Option<usize>,
    pub default_view: View,
    pub auto_fit_on_open: bool,
    pub default_layout: LayoutKind,
    pub default_map_theme: String,
    pub default_edge_style: EdgeStyle,
    pub top_bar: settings::ToolbarConfig,
    pub show_preferences: bool,
    pub prefs_tab: preferences::PrefsTab,
    pub theme_gen: u64,
    pub vault: vault_panel::VaultState,
    child_procs: Vec<std::process::Child>,
    last_reap: f64,
    pub status: Option<(String, f64)>,
    pub error: Option<String>,
    pub pending: Option<Pending>,
    pub allow_close: bool,
    /// Tab presses taken out of egui's input (egui would move focus with them).
    pub tabs: Vec<egui::Modifiers>,
    /// Tab pressed while editing a title.
    pub edit_tab: Option<egui::Modifiers>,
    pub text_focus: bool,
    pub show_help: bool,
    pub inspector: inspector::Buffers,
    pub last_title: String,
    /// Native file dialog running on a background thread.
    pub file_dialog: Option<files::ActiveDialog>,
    /// Listens for MCP tool calls from agents.
    pub mcp: Option<mcp::Server>,
}

impl Default for App {
    fn default() -> Self {
        Self {
            open_tabs: vec![MapTab::new_blank(1)],
            active_tab: 0,
            closed_tabs: Vec::new(),
            next_tab_id: 2,
            tab_nav: Vec::new(),
            skip_dirty_on_quit: Vec::new(),
            marquee: None,
            pan_drag: false,
            ui_theme: UiTheme::System,
            omarchy: OmarchyPalette::default(),
            omarchy_watcher: None,
            pinch: None,
            saved_settings: Settings::default(),
            editing: None,
            last_edit_cursor: None,
            notes_cursor: None,
            last_text_target: TextTarget::None,
            last_canvas: Vec2::ZERO,
            topic_drag: None,
            outline_drag: None,
            clipboard: None,
            show_inspector: true,
            show_vault_panel: false,
            default_inspector_open: true,
            default_vault_panel_open: false,
            save_fold_state: false,
            default_map_layers: None,
            default_view: View::Map,
            auto_fit_on_open: true,
            default_layout: LayoutKind::default(),
            default_map_theme: theme::DEFAULT_THEME.to_string(),
            default_edge_style: EdgeStyle::default(),
            top_bar: settings::ToolbarConfig::default(),
            show_preferences: false,
            prefs_tab: preferences::PrefsTab::default(),
            theme_gen: 0,
            vault: vault_panel::VaultState::default(),
            child_procs: Vec::new(),
            last_reap: 0.0,
            status: None,
            error: None,
            pending: None,
            allow_close: false,
            tabs: Vec::new(),
            edit_tab: None,
            text_focus: false,
            show_help: false,
            inspector: Default::default(),
            last_title: String::new(),
            file_dialog: None,
            mcp: None,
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

pub const TITLE_EDIT_ID: &str = "bw-title-edit";
pub const NOTES_EDIT_ID: &str = "bw-notes-edit";

fn format_markers(action: FormatAction) -> Option<(&'static str, &'static str)> {
    match action {
        FormatAction::Bold => Some(("**", "**")),
        FormatAction::Italic => Some(("*", "*")),
        FormatAction::Underline => Some(("<u>", "</u>")),
        FormatAction::Strikethrough => Some(("~~", "~~")),
        FormatAction::Code => Some(("`", "`")),
        FormatAction::Highlight => Some(("==", "==")),
        FormatAction::Align(_) | FormatAction::SizeDelta(_) => None,
    }
}

#[derive(Clone, Debug)]
pub enum DropAction {
    Reorder { parent: TopicId, index: usize },
    Reparent { target: TopicId },
}

fn topic_move_action_availability(root: &Topic, sel: &str) -> (bool, bool, bool, bool) {
    let Some((parent, idx)) = root.parent_of(sel) else {
        return (false, false, false, false);
    };
    let sibling_count = root.find(&parent).map_or(0, |p| p.children.len());
    (idx > 0, idx + 1 < sibling_count, idx > 0, root.parent_of(&parent).is_some())
}

impl App {
    pub fn clear_transient_interactions(&mut self) {
        self.topic_drag = None;
        self.outline_drag = None;
        self.marquee = None;
        self.pan_drag = false;
    }

    pub fn move_action_availability(&self) -> (bool, bool, bool, bool) {
        topic_move_action_availability(self.tab().ed.root(), &self.tab().selected)
    }

    pub fn reorder_is_noop(&self, dragged_id: &str, parent: &str, index: usize) -> bool {
        if !self.tab().multi.is_empty() {
            return false;
        }
        let Some((old_parent, old_idx)) = self.tab().ed.root().parent_of(dragged_id) else {
            return true;
        };
        old_parent == parent && (index == old_idx || index == old_idx + 1)
    }

    pub fn apply_topic_drop(&mut self, ctx: &egui::Context, drag_id: &str, action: DropAction) -> bool {
        match action {
            DropAction::Reorder { parent, index } => {
                if self.tab().multi.is_empty() {
                    if self.tab_mut().ed.move_topic(drag_id, &parent, index) {
                        self.set_status(ctx, "Reordered topic");
                        return true;
                    }
                } else {
                    let sel = self.selection();
                    let moved = self.tab_mut().ed.move_many_at(&sel, &parent, index);
                    if moved > 0 {
                        self.set_status(ctx, format!("Reordered {moved} topics"));
                        return true;
                    }
                }
            }
            DropAction::Reparent { target } => {
                if self.tab().multi.is_empty() {
                    let n = self.tab().ed.topic(&target).map(|t| t.children.len()).unwrap_or(0);
                    if self.tab_mut().ed.move_topic(drag_id, &target, n) {
                        self.set_status(ctx, "Moved topic");
                        return true;
                    }
                } else {
                    let sel = self.selection();
                    let moved = self.tab_mut().ed.move_many(&sel, &target);
                    if moved > 0 {
                        self.set_status(ctx, format!("Moved {moved} topics"));
                        return true;
                    }
                }
            }
        }
        false
    }

    pub fn tab(&self) -> &MapTab {
        &self.open_tabs[self.active_tab.min(self.open_tabs.len() - 1)]
    }

    pub fn tab_mut(&mut self) -> &mut MapTab {
        let idx = self.active_tab.min(self.open_tabs.len() - 1);
        &mut self.open_tabs[idx]
    }

    pub fn tab_index_by_id(&self, id: u64) -> Option<usize> {
        self.open_tabs.iter().position(|t| t.id == id)
    }

    pub fn new_tab(&mut self, ctx: &egui::Context) {
        self.end_edit(ctx, true);
        self.clear_transient_interactions();
        tabs::open_new_tab(&mut self.open_tabs, &mut self.active_tab, &mut self.next_tab_id);
        let mut doc = bw_core::model::Document::default();
        self.apply_new_map_defaults(&mut doc);
        let (default_view, auto_fit) = (self.default_view, self.auto_fit_on_open);
        let tab = self.tab_mut();
        tab.ed.load(doc);
        tab.saved_rev = tab.ed.revision;
        tab.view = default_view;
        tab.auto_fit = auto_fit;
        tab.selected = tab.ed.root().id.clone();
        self.vault.invalidate_backlinks();
    }

    /// Applies the user's global new-map defaults (layout, map theme, line
    /// style, and default visible layer depth) to a freshly created document.
    pub fn apply_new_map_defaults(&self, doc: &mut bw_core::model::Document) {
        self.current_settings().apply_to_new_doc(doc);
    }

    pub fn current_settings(&self) -> Settings {
        Settings {
            theme: self.ui_theme,
            inspector_open: self.default_inspector_open,
            vault_panel_open: self.default_vault_panel_open,
            save_fold_state: self.save_fold_state,
            default_map_layers: self.default_map_layers,
            default_view: self.default_view,
            auto_fit_on_open: self.auto_fit_on_open,
            default_layout: self.default_layout,
            default_map_theme: self.default_map_theme.clone(),
            default_edge_style: self.default_edge_style,
            vault: self.vault.root().map(PathBuf::from),
            top_bar: self.top_bar.clone(),
        }
    }

    pub fn switch_tab(&mut self, ctx: &egui::Context, idx: usize) {
        if idx >= self.open_tabs.len() || idx == self.active_tab {
            return;
        }
        self.end_edit(ctx, true);
        self.clear_transient_interactions();
        self.tab_mut().clear_render_cache();
        self.active_tab = idx;
        if let Some(p) = self.tab().path.clone() {
            self.vault.reveal_file(&p);
        }
        self.vault.invalidate_backlinks();
    }

    pub fn next_tab(&mut self, ctx: &egui::Context) {
        if self.open_tabs.len() > 1 {
            let next = (self.active_tab + 1) % self.open_tabs.len();
            self.switch_tab(ctx, next);
        }
    }

    pub fn prev_tab(&mut self, ctx: &egui::Context) {
        if self.open_tabs.len() > 1 {
            let prev = (self.active_tab + self.open_tabs.len() - 1) % self.open_tabs.len();
            self.switch_tab(ctx, prev);
        }
    }

    pub fn request_close_tab(&mut self, ctx: &egui::Context, idx: usize) {
        if idx >= self.open_tabs.len() {
            return;
        }
        if self.open_tabs[idx].dirty() {
            self.pending = Some(Pending::CloseTab(idx));
        } else {
            self.force_close_tab(ctx, idx);
        }
    }

    pub fn force_close_tab(&mut self, ctx: &egui::Context, idx: usize) {
        if idx >= self.open_tabs.len() {
            return;
        }
        if idx == self.active_tab {
            self.end_edit(ctx, true);
            self.clear_transient_interactions();
            self.inspector.clear();
        }
        tabs::close_tab(
            &mut self.open_tabs,
            &mut self.active_tab,
            &mut self.closed_tabs,
            &mut self.next_tab_id,
            idx,
        );
        self.vault.invalidate_backlinks();
    }

    /// Closes all clean tabs except `keep_idx`. If any other tab has unsaved
    /// changes, prompts for the first dirty one.
    pub fn close_other_tabs(&mut self, ctx: &egui::Context, mut keep_idx: usize) {
        if keep_idx >= self.open_tabs.len() {
            return;
        }
        self.end_edit(ctx, true);
        let mut i = self.open_tabs.len();
        while i > 0 {
            i -= 1;
            if i == keep_idx {
                continue;
            }
            if !self.open_tabs[i].dirty() {
                self.force_close_tab(ctx, i);
                if i < keep_idx {
                    keep_idx -= 1;
                }
            }
        }
        if let Some(dirty_idx) = self.open_tabs.iter().enumerate().position(|(i, t)| i != keep_idx && t.dirty()) {
            self.pending = Some(Pending::CloseTab(dirty_idx));
        } else {
            self.switch_tab(ctx, keep_idx.min(self.open_tabs.len() - 1));
        }
    }

    pub fn reopen_closed_tab(&mut self, ctx: &egui::Context) {
        self.end_edit(ctx, true);
        self.clear_transient_interactions();
        match tabs::reopen_closed_tab(
            &mut self.open_tabs,
            &mut self.active_tab,
            &mut self.closed_tabs,
            &mut self.next_tab_id,
            self.save_fold_state,
        ) {
            Some(_) => {
                if let Some(p) = self.tab().path.clone() {
                    self.vault.reveal_file(&p);
                }
                self.vault.invalidate_backlinks();
            }
            None => self.set_status(ctx, "No recently closed tabs"),
        }
    }

    pub fn any_dirty(&self) -> bool {
        tabs::any_dirty(&self.open_tabs)
    }

    pub fn reconcile_visible_selection(&mut self, ctx: Option<&egui::Context>) {
        let visible: std::collections::HashSet<TopicId> =
            self.tab().ed.root().visible_order().into_iter().map(|(id, _)| id).collect();
        if let Some(edit_id) = self.editing.as_ref().map(|e| e.id.clone()) {
            if !visible.contains(&edit_id) {
                if let Some(c) = ctx {
                    self.end_edit(c, true);
                } else {
                    self.editing = None;
                }
            }
        }
        let sel = self.tab().selected.clone();
        if !visible.contains(&sel) {
            let mut cur = sel;
            while let Some((parent, _)) = self.tab().ed.root().parent_of(&cur) {
                if visible.contains(&parent) {
                    self.select(parent);
                    break;
                }
                cur = parent;
            }
        }
        self.tab_mut().multi.retain(|id| visible.contains(id));
        if self.tab().multi.len() <= 1 {
            self.tab_mut().multi.clear();
        }
    }

    pub fn set_collapsed(&mut self, id: &str, collapsed: bool) -> bool {
        let record = self.save_fold_state;
        let changed = self.tab_mut().ed.set_collapsed_with_history(id, collapsed, record);
        if changed && collapsed {
            self.reconcile_visible_selection(None);
        }
        changed
    }

    pub fn toggle_collapsed(&mut self, id: &str) -> bool {
        let record = self.save_fold_state;
        let changed = self.tab_mut().ed.toggle_collapsed_with_history(id, record);
        if changed {
            self.reconcile_visible_selection(None);
        }
        changed
    }

    pub fn set_collapsed_many(&mut self, ids: &[TopicId], collapsed: bool) -> bool {
        let record = self.save_fold_state;
        let changed = self.tab_mut().ed.set_collapsed_many_with_history(ids, collapsed, record);
        if changed && collapsed {
            self.reconcile_visible_selection(None);
        }
        changed
    }

    pub fn expand_all(&mut self) -> bool {
        let record = self.save_fold_state;
        self.tab_mut().ed.expand_all_with_history(record)
    }

    pub fn expand_layer(&mut self) -> bool {
        let record = self.save_fold_state;
        self.tab_mut().ed.expand_layer_with_history(record)
    }

    pub fn collapse_layer(&mut self) -> bool {
        let record = self.save_fold_state;
        let changed = self.tab_mut().ed.collapse_layer_with_history(record);
        if changed {
            self.reconcile_visible_selection(None);
        }
        changed
    }

    pub fn first_dirty_tab(&self) -> Option<usize> {
        tabs::first_dirty(&self.open_tabs)
    }

    fn first_unskipped_dirty_tab(&self) -> Option<usize> {
        self.open_tabs.iter().position(|t| t.dirty() && !self.skip_dirty_on_quit.contains(&t.id))
    }

    /// Applies bold, italic, underline, strikethrough, code, highlight,
    /// alignment, or font-size step to the active title edit, focused notes
    /// buffer, or selected topic(s).
    pub fn apply_format_action(&mut self, ctx: &egui::Context, action: FormatAction) {
        // 1. Inline title editing takes highest priority for inline markers.
        if let Some(markers) = format_markers(action) {
            if let Some(e) = self.editing.as_mut() {
                let len = e.buf.chars().count();
                let (s, end) = self.last_edit_cursor.unwrap_or((len, len));
                let (new_buf, ns, ne) = toggle_wrap_marker(&e.buf, s, end, markers.0, markers.1);
                let id = e.id.clone();
                e.buf = new_buf.clone();
                e.refocus_cursor = Some((ns, ne));
                self.last_edit_cursor = Some((ns, ne));
                self.tab_mut().ed.set_title(&id, &new_buf);
                ctx.request_repaint();
                return;
            }
            // 2. If notes editor was the active text target, toggle markers there
            // and restore focus + selection so toolbar buttons work seamlessly.
            if self.last_text_target == TextTarget::Notes {
                self.toggle_inline_in_notes(markers.0, markers.1);
                let notes_id = egui::Id::new(NOTES_EDIT_ID);
                ctx.memory_mut(|m| m.request_focus(notes_id));
                if let Some((ns, ne)) = self.notes_cursor {
                    if let Some(mut st) = egui::TextEdit::load_state(ctx, notes_id) {
                        st.cursor.set_char_range(Some(egui::text::CCursorRange::two(
                            egui::text::CCursor::new(ns),
                            egui::text::CCursor::new(ne),
                        )));
                        st.store(ctx, notes_id);
                    }
                }
                ctx.request_repaint();
                return;
            }
        }

        // 3. Topic-level formatting on the active selection.
        let tab = self.tab_mut();
        let ids = tab.selection();
        let primary = tab.selected.clone();
        let Some(topic) = tab.ed.topic(&primary).cloned() else { return };
        let sheet = tab.ed.sheet();
        let th = theme::by_name(&sheet.theme);
        let (depth, branch) = theme::branch_index_of(&sheet.root, &primary).unwrap_or((0, 0));
        let inherited = theme::inherited_line_color(&sheet.root, &primary);
        let mut eff = topic.style.clone();
        eff.line_color = inherited;
        let resolved = th.resolve(&eff, depth, branch);

        match action {
            FormatAction::Bold => {
                let next = !resolved.bold;
                tab.ed.set_style_many(&ids, "bold", |s| s.bold = Some(next));
            }
            FormatAction::Italic => {
                let next = !resolved.italic;
                tab.ed.set_style_many(&ids, "italic", |s| s.italic = Some(next));
            }
            FormatAction::Underline => {
                let next = !resolved.text_underline;
                tab.ed.set_style_many(&ids, "underline", |s| s.underline = Some(next));
            }
            FormatAction::Strikethrough => {
                let next = !resolved.strikethrough;
                tab.ed.set_style_many(&ids, "strikethrough", |s| s.strikethrough = Some(next));
            }
            FormatAction::Align(align) => {
                tab.ed.set_style_many(&ids, "align", |s| s.text_align = Some(align));
            }
            FormatAction::SizeDelta(delta) => {
                let next = (resolved.font_size + delta as f32).clamp(8.0, 48.0).round();
                tab.ed.set_style_many(&ids, "size", |s| s.font_size = Some(next));
            }
            FormatAction::Code | FormatAction::Highlight => {
                let (open, close) = format_markers(action).unwrap();
                for id in ids {
                    if let Some(title) = tab.ed.topic(&id).map(|t| t.title.clone()) {
                        let len = title.chars().count();
                        let (new_title, _, _) = toggle_wrap_marker(&title, 0, len, open, close);
                        if new_title != title {
                            tab.ed.set_title(&id, &new_title);
                        }
                    }
                }
            }
        }
        ctx.request_repaint();
    }

    /// Toggles inline markdown markers directly inside the selected topic's notes buffer.
    pub fn toggle_inline_in_notes(&mut self, open: &str, close: &str) {
        let id = self.tab().selected.clone();
        let Some(topic) = self.tab().ed.topic(&id).cloned() else { return };
        let rev = self.tab().ed.revision;
        self.inspector.sync_for_topic(&id, rev, &topic);

        let len = self.inspector.notes.chars().count();
        let (s, e) = self.notes_cursor.unwrap_or((len, len));
        let (new_notes, ns, ne) = toggle_wrap_marker(&self.inspector.notes, s, e, open, close);
        self.inspector.notes = new_notes.clone();
        self.notes_cursor = Some((ns, ne));
        self.last_text_target = TextTarget::Notes;

        let rev = {
            let tab = self.tab_mut();
            tab.ed.set_notes(&id, &new_notes);
            tab.ed.revision
        };
        self.inspector.set_synced_rev(rev);
    }

    pub fn accent(&self) -> Color32 {
        omarchy::accent_color(self.ui_theme, &self.omarchy)
    }

    pub fn modal_open(&self) -> bool {
        self.pending.is_some()
            || self.error.is_some()
            || self.vault.prompt.is_some()
            || self.vault.quick_switcher.is_some()
            || self.vault.link_picker.is_some()
    }

    pub fn dirty(&self) -> bool {
        self.tab().dirty()
    }

    pub fn select(&mut self, id: TopicId) {
        self.last_text_target = TextTarget::None;
        self.tab_mut().select(id);
    }

    /// Every selected topic (at least one).
    pub fn selection(&self) -> Vec<TopicId> {
        self.tab().selection()
    }

    pub fn is_selected(&self, id: &str) -> bool {
        self.tab().is_selected(id)
    }

    /// Ctrl+click: adds a topic to the selection, or takes it out.
    pub fn toggle_select(&mut self, id: TopicId) {
        self.last_text_target = TextTarget::None;
        self.tab_mut().toggle_select(id);
    }

    /// Selects a set of topics (a selection box, Select all). With `add`,
    /// keeps what was already selected.
    pub fn select_many(&mut self, ids: Vec<TopicId>, add: bool) {
        self.last_text_target = TextTarget::None;
        self.tab_mut().select_many(ids, add);
    }

    pub fn set_status(&mut self, ctx: &egui::Context, msg: impl Into<String>) {
        self.status = Some((msg.into(), ctx.input(|i| i.time)));
    }

    /// Start editing a topic's title. `initial` replaces the title (typing
    /// straight onto a topic); `None` keeps it and selects it all.
    pub fn begin_edit(&mut self, id: TopicId, area: Area, initial: Option<String>) {
        let Some(t) = self.tab().ed.topic(&id) else { return };
        let original = t.title.clone();
        let (buf, select_all) = match initial {
            Some(s) => (s, false),
            None => (original.clone(), true),
        };
        self.select(id.clone());
        if buf != original {
            self.tab_mut().ed.set_title(&id, &buf);
        }
        self.tab_mut().area = area;
        self.last_text_target = TextTarget::Title;
        self.last_edit_cursor = None;
        self.editing = Some(EditState {
            id,
            buf,
            original,
            area,
            first_frame: true,
            select_all,
            refocus_cursor: None,
        });
    }

    pub fn end_edit(&mut self, ctx: &egui::Context, keep: bool) {
        let Some(e) = self.editing.take() else { return };
        if !keep {
            self.tab_mut().ed.set_title(&e.id, &e.original);
        }
        self.tab_mut().ed.break_coalescing();
        ctx.memory_mut(|m| m.surrender_focus(egui::Id::new(TITLE_EDIT_ID)));
        self.text_focus = false;
    }

    /// Keeps the selection pointing at a topic that exists (after undo, etc.).
    pub fn fix_selection(&mut self) {
        self.tab_mut().fix_selection();
        if let Some(e) = &self.editing {
            if self.tab().ed.topic(&e.id).is_none() {
                self.editing = None;
            }
        }
    }

    pub fn undo(&mut self, ctx: &egui::Context) {
        self.end_edit(ctx, true);
        if !self.tab_mut().ed.undo() {
            self.set_status(ctx, "Nothing to undo");
        }
        self.fix_selection();
    }

    pub fn redo(&mut self, ctx: &egui::Context) {
        self.end_edit(ctx, true);
        if !self.tab_mut().ed.redo() {
            self.set_status(ctx, "Nothing to redo");
        }
        self.fix_selection();
    }

    /// Resolves and opens a topic link (another map, a heading in this map, or an external URL).
    pub fn follow_link(&mut self, ctx: &egui::Context, raw: &str) {
        let cur_path = self.tab().path.clone();
        let Some(target) = vault::resolve_link(raw, cur_path.as_deref(), self.vault.root(), &self.vault.files) else {
            self.set_status(ctx, "Could not resolve link (open a vault or save this map first)");
            return;
        };
        match target {
            LinkTarget::ExternalUrl(url) => self.open_external_url(ctx, &url),
            LinkTarget::InMapHeading(heading) => {
                if !self.jump_to_heading(&heading) {
                    self.set_status(ctx, format!("No topic matching \"{heading}\""));
                }
            }
            LinkTarget::MapFile { path, heading, exists } => {
                if exists {
                    if cur_path.as_deref() == Some(path.as_path()) {
                        if let Some(h) = heading {
                            if !self.jump_to_heading(&h) {
                                self.set_status(ctx, format!("No topic matching \"{h}\""));
                            }
                        }
                    } else {
                        self.open_file_at(path, heading);
                    }
                } else {
                    self.vault.prompt = Some(VaultPrompt::CreateLinkedMap { path, heading });
                }
            }
        }
    }

    /// Jumps to and selects a topic matching `heading` (searching active sheet first, then all sheets).
    pub fn jump_to_heading(&mut self, heading: &str) -> bool {
        let tab = self.tab_mut();
        if let Some(id) = vault::find_topic_by_title(tab.ed.root(), heading) {
            tab.select(id);
            return true;
        }
        for i in 0..tab.ed.doc.sheets.len() {
            if i == tab.ed.active {
                continue;
            }
            if let Some(id) = vault::find_topic_by_title(&tab.ed.doc.sheets[i].root, heading) {
                tab.ed.select_sheet(i);
                tab.select(id);
                tab.fit_pending = true;
                return true;
            }
        }
        false
    }

    pub fn open_external_url(&mut self, ctx: &egui::Context, url: &str) {
        self.reap_children();
        let mut cmd = if cfg!(target_os = "macos") {
            let mut c = std::process::Command::new("open");
            c.arg(url);
            c
        } else if cfg!(windows) {
            let mut c = std::process::Command::new("cmd");
            c.args(["/C", "start", "", url]);
            c
        } else {
            let mut c = std::process::Command::new("xdg-open");
            c.arg(url);
            c
        };
        cmd.stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        match cmd.spawn() {
            Ok(child) => {
                if self.child_procs.len() < 64 {
                    self.child_procs.push(child);
                }
                self.set_status(ctx, format!("Opened {url}"));
            }
            Err(e) => self.error = Some(format!("Could not open {url}:\n{e}")),
        }
    }

    fn reap_children(&mut self) {
        self.child_procs.retain_mut(|c| matches!(c.try_wait(), Ok(None)));
    }

    pub fn navigate_back(&mut self, ctx: &egui::Context) {
        if self.vault.can_back() {
            self.run_pending(ctx, Pending::HistoryMove { delta: -1 });
        }
    }

    pub fn navigate_forward(&mut self, ctx: &egui::Context) {
        if self.vault.can_forward() {
            self.run_pending(ctx, Pending::HistoryMove { delta: 1 });
        }
    }

    fn update_title(&mut self, ctx: &egui::Context) {
        let tab = self.tab();
        let name = tab
            .path
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().to_string())
            .or_else(|| tab.import_name.as_ref().map(|n| format!("{n} (imported)")))
            .unwrap_or_else(|| tab.tab_title());
        let title = format!("{}{name} — Branchwork", if tab.dirty() { "• " } else { "" });
        if title != self.last_title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.last_title = title;
        }
    }

    /// Follow system (including Omarchy live), light, or dark for menus and panels.
    pub fn set_ui_theme(&mut self, ctx: &egui::Context, theme: UiTheme) {
        self.ui_theme = theme;
        self.theme_gen = self.theme_gen.wrapping_add(1);
        omarchy::apply_style(ctx, theme, &self.omarchy);
        if let Some(ic) = omarchy::icon_data_for_theme(theme, &self.omarchy) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Icon(Some(Arc::new(ic))));
        }
    }

    fn save_settings_if_changed(&mut self, _ctx: &egui::Context) {
        let now = self.current_settings();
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
            let prompt_idx = match &p {
                Pending::CloseTab(idx) => (*idx < self.open_tabs.len()).then_some(*idx),
                Pending::Quit => self.first_unskipped_dirty_tab(),
                Pending::New | Pending::Open | Pending::OpenPath { .. } | Pending::HistoryMove { .. } => {
                    Some(self.active_tab)
                }
            };
            let Some(idx) = prompt_idx else {
                self.pending = None;
                if matches!(p, Pending::Quit) {
                    self.run_pending(ctx, Pending::Quit);
                }
                return;
            };
            let tab_name = self.open_tabs[idx].tab_title();
            let tab_id = self.open_tabs[idx].id;
            let body = format!("\"{tab_name}\" has unsaved changes.");
            egui::Window::new("Unsaved changes")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    ui.label(body);
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.button("Save").clicked() {
                            self.pending = None;
                            if idx != self.active_tab {
                                self.switch_tab(ctx, idx);
                            }
                            self.save_then(ctx, Some(p.clone()));
                        }
                        if ui.button("Don't save").clicked() {
                            self.pending = None;
                            match &p {
                                Pending::Quit => {
                                    self.skip_dirty_on_quit.push(tab_id);
                                    self.run_pending(ctx, Pending::Quit);
                                }
                                _ => self.run_pending(ctx, p.clone()),
                            }
                        }
                        if ui.button("Cancel").clicked() {
                            self.pending = None;
                            self.skip_dirty_on_quit.clear();
                        }
                    });
                });
        }
    }

    /// Runs an action now if there are no unsaved changes, otherwise asks first.
    pub fn guard(&mut self, ctx: &egui::Context, action: Pending) {
        match &action {
            Pending::OpenPath { .. } | Pending::HistoryMove { .. } | Pending::Open => {
                // Browser-style tabs: opening files never forces discarding the current tab.
                self.run_pending(ctx, action);
            }
            Pending::CloseTab(idx) => self.request_close_tab(ctx, *idx),
            Pending::Quit => {
                self.skip_dirty_on_quit.clear();
                if self.any_dirty() {
                    self.pending = Some(Pending::Quit);
                } else {
                    self.run_pending(ctx, Pending::Quit);
                }
            }
            Pending::New => {
                if self.dirty() {
                    self.pending = Some(action);
                } else {
                    self.run_pending(ctx, action);
                }
            }
        }
    }

    pub(crate) fn run_pending(&mut self, ctx: &egui::Context, action: Pending) {
        match action {
            Pending::New => self.new_doc(),
            Pending::Open => self.open_dialog(ctx),
            Pending::OpenPath { path, heading } => self.open_file_at(path, heading),
            Pending::HistoryMove { delta } => {
                let target = if delta < 0 {
                    self.vault.peek_back().map(|p| (p, self.vault.history_pos.unwrap() - 1))
                } else {
                    self.vault.peek_forward().map(|p| (p, self.vault.history_pos.unwrap() + 1))
                };
                if let Some((path, new_pos)) = target {
                    self.vault.history_pos = Some(new_pos);
                    self.vault.navigating_history = true;
                    self.open_file_at(path, None);
                }
            }
            Pending::CloseTab(idx) => self.force_close_tab(ctx, idx),
            Pending::Quit => {
                if self.first_unskipped_dirty_tab().is_some() {
                    self.pending = Some(Pending::Quit);
                } else {
                    self.skip_dirty_on_quit.clear();
                    self.allow_close = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
        }
    }
}

/// Minimum width reserved for the central Map canvas so side panels can never
/// cover or crush the map in the middle.
pub fn min_center_width(screen_w: f32) -> f32 {
    (screen_w * 0.30).clamp(180.0, 360.0).min(screen_w)
}

/// Dynamic `(min, max)` width bounds for the left Vault sidebar.
pub fn compute_vault_bounds(
    screen_w: f32,
    inspector_open: bool,
    outline_open: bool,
) -> (f32, f32) {
    let min_center = min_center_width(screen_w);
    let insp_reserve = if inspector_open { 200.0 } else { 30.0 };
    let outline_reserve = if outline_open { 200.0 } else { 0.0 };
    let min_w = if screen_w < 900.0 { 130.0 } else { 170.0 };
    let budget = (screen_w - min_center - insp_reserve - outline_reserve).max(min_w);
    let max_w = budget.min(420.0).max(min_w);
    (min_w, max_w)
}

/// Dynamic `(min, max)` width bounds for the right Details panel.
pub fn compute_inspector_bounds(
    screen_w: f32,
    vault_used: f32,
    outline_open: bool,
) -> (f32, f32) {
    let min_center = min_center_width(screen_w);
    let outline_reserve = if outline_open { 200.0 } else { 0.0 };
    let min_w = if screen_w < 900.0 { 160.0 } else { 200.0 };
    let budget = (screen_w - vault_used - min_center - outline_reserve).max(min_w);
    let max_w = budget.min(460.0).max(min_w);
    (min_w, max_w)
}

/// Dynamic `(min, max)` width bounds for the Outline panel in Split view.
pub fn compute_outline_bounds(
    screen_w: f32,
    vault_used: f32,
    inspector_used: f32,
) -> (f32, f32) {
    let min_center = min_center_width(screen_w);
    let min_w = if screen_w < 900.0 { 150.0 } else { 190.0 };
    let budget = (screen_w - vault_used - inspector_used - min_center).max(min_w);
    let max_w = budget.min((screen_w * 0.45).max(min_w)).max(min_w);
    (min_w, max_w)
}

impl eframe::App for App {
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        // Stop reading winit's Wayland connection before it closes.
        if let Some(p) = &mut self.pinch {
            p.stop();
        }
        if let Some(w) = &mut self.omarchy_watcher {
            w.stop();
        }
        if let Some(s) = &self.mcp {
            s.stop();
        }
    }

    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw: &mut egui::RawInput) {
        if let Some(p) = &self.pinch {
            p.drain_into(&mut raw.events);
        }

        // Ctrl+Tab / Ctrl+Shift+Tab always switch tabs rather than moving focus
        // or inserting a subtopic.
        // When no text field has focus, plain Tab means "add child" / "indent".
        // While a title is being edited, plain Tab commits it and then acts as usual.
        // In other text fields (notes, labels) plain Tab is left alone.
        let editing = self.editing.is_some();
        let text_focus = self.text_focus;
        raw.events.retain(|e| match e {
            egui::Event::Key { key: egui::Key::Tab, pressed, modifiers, .. } => {
                if modifiers.command {
                    if *pressed {
                        self.tab_nav.push(if modifiers.shift { -1 } else { 1 });
                    }
                    return false;
                }
                if text_focus && !editing {
                    return true;
                }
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
        // Apply live Omarchy theme / Hyprland rounding updates immediately.
        if let Some(next_palette) = self.omarchy_watcher.as_ref().and_then(|w| w.poll()) {
            self.omarchy = next_palette;
            self.theme_gen = self.theme_gen.wrapping_add(1);
            omarchy::apply_style(ctx, self.ui_theme, &self.omarchy);
            if let Some(ic) = omarchy::icon_data_for_theme(self.ui_theme, &self.omarchy) {
                ctx.send_viewport_cmd(egui::ViewportCommand::Icon(Some(Arc::new(ic))));
            }
        }

        let now = ctx.input(|i| i.time);
        if now - self.last_reap > 5.0 {
            self.reap_children();
            self.last_reap = now;
        }

        self.poll_file_dialog(ctx);
        if ctx.input(|i| i.viewport().close_requested()) && !self.allow_close && self.any_dirty() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.skip_dirty_on_quit.clear();
            self.pending = Some(Pending::Quit);
        }
        if let Some(path) = ctx.input(|i| i.raw.dropped_files.first().and_then(|f| f.path.clone())) {
            if path.is_dir() {
                self.vault.open_vault(path);
                self.show_vault_panel = true;
            } else {
                self.open_file_at(path, None);
            }
        }

        mcp::Server::process(self, ctx);
        self.fix_selection();
        if !self.modal_open() {
            keys::handle(self, ctx);
        }
        self.tab_nav.clear();
        self.tabs.clear();
        self.fix_selection();
        let active_path = self.tab().path.clone();
        self.vault.refresh_backlinks_if_needed(active_path.as_deref());

        menus::top_bar(self, ctx);
        menus::bottom_bar(self, ctx);

        let screen_w = ctx.screen_rect().width().max(320.0);
        let view = self.tab().view;
        let outline_open = view == View::Both;
        let (vault_min, vault_max) = compute_vault_bounds(screen_w, self.show_inspector, outline_open);
        let vault_used = vault_panel::show_sidebar(self, ctx, vault_min, vault_max);

        let was_inspector_open = self.show_inspector;
        let (insp_min, insp_max) = compute_inspector_bounds(screen_w, vault_used, outline_open);
        let inspector_used = if self.show_inspector {
            let resp = egui::SidePanel::right("inspector")
                .resizable(true)
                .default_width(270.0_f32.clamp(insp_min, insp_max))
                .width_range(insp_min..=insp_max)
                .show(ctx, |ui| {
                    inspector::show(self, ui);
                });
            resp.response.rect.width()
        } else {
            // Collapsed: a thin strip with a button to bring the panel back.
            let resp = egui::SidePanel::right("inspector_closed").resizable(false).exact_width(30.0).show(ctx, |ui| {
                ui.add_space(4.0);
                let rounding = ui.visuals().widgets.inactive.rounding;
                if icons::icon_button(ui, Vec2::new(22.0, 22.0), true, false, rounding, |p, c, col| {
                    icons::paint_arrow_left(p, c, 10.5, col);
                })
                .on_hover_text("Show Details panel")
                .clicked()
                {
                    self.show_inspector = true;
                }
            });
            resp.response.rect.width()
        };
        if was_inspector_open && !self.show_inspector {
            self.inspector.clear();
        }

        let view = self.tab().view;
        match view {
            View::Map => canvas::central(self, ctx),
            View::Outline => {
                egui::CentralPanel::default().show(ctx, |ui| outline::show(self, ui, false));
            }
            View::Both => {
                let (out_min, out_max) = compute_outline_bounds(screen_w, vault_used, inspector_used);
                egui::SidePanel::left("outline")
                    .resizable(true)
                    .default_width(300.0_f32.clamp(out_min, out_max))
                    .width_range(out_min..=out_max)
                    .show(ctx, |ui| {
                        outline::show(self, ui, true);
                    });
                canvas::central(self, ctx);
            }
        }
        self.modals(ctx);
        preferences::show(self, ctx);
        vault_panel::show_modals(self, ctx);
        self.update_title(ctx);
        self.save_settings_if_changed(ctx);
        self.text_focus = ctx.wants_keyboard_input();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panel_bounds_always_preserve_center_map_space() {
        for screen_w in [640.0_f32, 900.0, 1280.0, 1920.0] {
            let min_c = min_center_width(screen_w);
            for vault_open in [false, true] {
                for insp_open in [false, true] {
                    for outline_open in [false, true] {
                        let (vmin, vmax) = compute_vault_bounds(screen_w, insp_open, outline_open);
                        assert!(vmin <= vmax);
                        let vault_used = if vault_open { vmax } else { 0.0 };

                        let (imin, imax) = compute_inspector_bounds(screen_w, vault_used, outline_open);
                        assert!(imin <= imax);
                        let insp_used = if insp_open { imax } else { 30.0 };

                        let out_used = if outline_open {
                            let (omin, omax) = compute_outline_bounds(screen_w, vault_used, insp_used);
                            assert!(omin <= omax);
                            omax
                        } else {
                            0.0
                        };

                        let remaining = screen_w - vault_used - insp_used - out_used;
                        if screen_w >= 900.0 {
                            assert!(
                                remaining + 0.5 >= min_c,
                                "screen={screen_w} vault={vault_used} insp={insp_used} out={out_used} rem={remaining} < {min_c}"
                            );
                        } else {
                            assert!(
                                remaining >= 0.0 || (!vault_open || !insp_open || !outline_open),
                                "extreme narrow layout check: rem={remaining}"
                            );
                        }
                    }
                }
            }
        }
    }
}
