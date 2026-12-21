//! Obsidian-style vault file explorer sidebar, Quick Switcher (Ctrl+P),
//! Link-to-Map picker (Ctrl+L), and file/folder prompts.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use bw_core::io::Format;
use bw_core::model::TopicId;
use bw_core::vault::{self, Backlink, ObsidianVault, VaultEntry, VaultFileRef, VaultTree};
use eframe::egui::{self, Key, RichText, Stroke, Vec2};

use crate::{icons, omarchy, App};

pub enum VaultPrompt {
    NewMap { dir: PathBuf, name: String, first_frame: bool },
    NewFolder { dir: PathBuf, name: String, first_frame: bool },
    Rename { path: PathBuf, name: String, first_frame: bool },
    DeleteConfirm { path: PathBuf, is_dir: bool },
    CreateLinkedMap { path: PathBuf, heading: Option<String> },
}

pub struct PickerState {
    pub query: String,
    pub selected: usize,
    pub first_frame: bool,
}

impl PickerState {
    fn new() -> Self {
        Self { query: String::new(), selected: 0, first_frame: true }
    }
}

pub struct LinkPickerState {
    pub topic_id: TopicId,
    pub picker: PickerState,
}

pub struct VaultState {
    pub tree: Option<Arc<VaultTree>>,
    pub files: Vec<VaultFileRef>,
    pub discovered: Arc<[ObsidianVault]>,
    pub expanded: HashSet<PathBuf>,
    pub filter: String,
    pub selected_folder: Option<PathBuf>,
    pub backlinks: Arc<[Backlink]>,
    backlinks_for: Option<PathBuf>,
    pub prompt: Option<VaultPrompt>,
    pub quick_switcher: Option<PickerState>,
    pub link_picker: Option<LinkPickerState>,
    /// Navigation history for Back/Forward between maps.
    pub history: Vec<PathBuf>,
    pub history_pos: Option<usize>,
    /// Skip pushing to history when navigating via Back/Forward.
    pub navigating_history: bool,
}

impl Default for VaultState {
    fn default() -> Self {
        Self {
            tree: None,
            files: Vec::new(),
            discovered: vault::discover_obsidian_vaults().into(),
            expanded: HashSet::new(),
            filter: String::new(),
            selected_folder: None,
            backlinks: Arc::from([]),
            backlinks_for: None,
            prompt: None,
            quick_switcher: None,
            link_picker: None,
            history: Vec::new(),
            history_pos: None,
            navigating_history: false,
        }
    }
}

impl VaultState {
    pub fn root(&self) -> Option<&Path> {
        self.tree.as_ref().map(|t| t.root.as_path())
    }

    pub fn open_vault(&mut self, root: PathBuf) {
        if !root.is_dir() {
            return;
        }
        let tree = VaultTree::scan(&root);
        self.files = tree.all_files();
        self.expanded.clear();
        self.selected_folder = Some(root);
        self.tree = Some(Arc::new(tree));
        self.backlinks_for = None;
        self.backlinks = Arc::from([]);
    }

    pub fn close_vault(&mut self) {
        self.tree = None;
        self.files.clear();
        self.expanded.clear();
        self.selected_folder = None;
        self.backlinks = Arc::from([]);
        self.backlinks_for = None;
        self.filter.clear();
    }

    pub fn refresh(&mut self) {
        if let Some(root) = self.root().map(Path::to_path_buf) {
            if root.is_dir() {
                let tree = VaultTree::scan(&root);
                let mut valid_folders = HashSet::new();
                collect_folder_paths(&tree.entries, &mut valid_folders);
                self.expanded.retain(|p| valid_folders.contains(p));
                if self.expanded.capacity() > self.expanded.len().saturating_mul(4).max(32) {
                    self.expanded.shrink_to_fit();
                }
                self.files = tree.all_files();
                self.tree = Some(Arc::new(tree));
                self.backlinks_for = None;
            }
        }
        self.discovered = vault::discover_obsidian_vaults().into();
    }

    /// Expands ancestor folders of `file` inside the open vault so it is visible.
    pub fn reveal_file(&mut self, file: &Path) {
        let Some(root) = self.root().map(Path::to_path_buf) else { return };
        if !file.starts_with(&root) {
            return;
        }
        let mut cur = file.parent();
        while let Some(dir) = cur {
            if dir == root {
                break;
            }
            self.expanded.insert(dir.to_path_buf());
            cur = dir.parent();
        }
    }

    pub fn refresh_backlinks_if_needed(&mut self, current_file: Option<&Path>) {
        let Some(root) = self.root().map(Path::to_path_buf) else {
            if !self.backlinks.is_empty() {
                self.backlinks = Arc::from([]);
            }
            self.backlinks_for = None;
            return;
        };
        let target = current_file.map(Path::to_path_buf);
        if self.backlinks_for == target {
            return;
        }
        self.backlinks_for = target.clone();
        self.backlinks = target
            .map(|file| vault::find_backlinks(&file, &root, &self.files))
            .unwrap_or_default()
            .into();
    }

    pub fn invalidate_backlinks(&mut self) {
        self.backlinks_for = None;
    }

    pub fn record_visit(&mut self, path: PathBuf) {
        if self.navigating_history {
            self.navigating_history = false;
            return;
        }
        if let Some(pos) = self.history_pos {
            if self.history.get(pos).is_some_and(|p| p == &path) {
                return;
            }
            self.history.truncate(pos + 1);
        }
        self.history.push(path);
        if self.history.len() > 100 {
            self.history.remove(0);
        }
        self.history_pos = Some(self.history.len() - 1);
    }

    pub fn can_back(&self) -> bool {
        self.history_pos.is_some_and(|p| p > 0)
    }

    pub fn can_forward(&self) -> bool {
        self.history_pos.is_some_and(|p| p + 1 < self.history.len())
    }

    pub fn peek_back(&self) -> Option<PathBuf> {
        let pos = self.history_pos?;
        (pos > 0).then(|| self.history[pos - 1].clone())
    }

    pub fn peek_forward(&self) -> Option<PathBuf> {
        let pos = self.history_pos?;
        (pos + 1 < self.history.len()).then(|| self.history[pos + 1].clone())
    }

    pub fn open_quick_switcher(&mut self) {
        self.quick_switcher = Some(PickerState::new());
    }

    pub fn open_link_picker(&mut self, topic_id: TopicId) {
        self.link_picker = Some(LinkPickerState { topic_id, picker: PickerState::new() });
    }

    pub fn toggle_link_picker(&mut self, topic_id: TopicId) {
        if self.link_picker.is_some() {
            self.link_picker = None;
        } else {
            self.open_link_picker(topic_id);
        }
    }
}

// ---- sidebar ----------------------------------------------------------------

/// Renders the left vault sidebar within `[min_w, max_w]` and returns the width
/// it occupied on screen.
pub fn show_sidebar(app: &mut App, ctx: &egui::Context, min_w: f32, max_w: f32) -> f32 {
    if !app.show_vault_panel {
        if app.vault.tree.is_none() {
            return 0.0;
        }
        let resp = egui::SidePanel::left("vault_closed").resizable(false).exact_width(30.0).show(ctx, |ui| {
            ui.add_space(4.0);
            let rounding = ui.visuals().widgets.inactive.rounding;
            if icons::icon_button(ui, Vec2::new(22.0, 22.0), true, false, rounding, |p, c, col| {
                icons::paint_arrow_right(p, c, 10.5, col);
            })
            .on_hover_text("Show vault files (Ctrl+Shift+B)")
            .clicked()
            {
                app.show_vault_panel = true;
            }
        });
        return resp.response.rect.width();
    }

    let min_w = min_w.max(120.0);
    let max_w = max_w.max(min_w);
    let default_w = 240.0_f32.clamp(min_w, max_w);
    let resp = egui::SidePanel::left("vault")
        .resizable(true)
        .default_width(default_w)
        .width_range(min_w..=max_w)
        .show(ctx, |ui| {
            if app.vault.tree.is_some() {
                show_vault_explorer(app, ui);
            } else {
                show_empty_vault_state(app, ui);
            }
        });
    resp.response.rect.width()
}

fn show_empty_vault_state(app: &mut App, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    let panel_w = ui.available_width().max(100.0);
    ui.set_max_width(panel_w);
    let rounding = egui::Rounding::same(5.0);

    ui.allocate_ui_with_layout(
        Vec2::new(panel_w, 24.0),
        egui::Layout::right_to_left(egui::Align::Center),
        |ui| {
            if icons::icon_button(ui, Vec2::new(22.0, 22.0), true, false, rounding, |p, c, col| {
                icons::paint_arrow_left(p, c, 10.0, col);
            })
            .on_hover_text("Hide vault panel (Ctrl+Shift+B)")
            .clicked()
            {
                app.show_vault_panel = false;
            }
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                let rem = ui.available_width().max(20.0);
                ui.set_max_width(rem);
                ui.add(egui::Label::new(omarchy::ui_panel_title("Vault")).truncate());
            });
        },
    );
    ui.separator();
    ui.add_space(6.0);
    ui.label(omarchy::ui_body("Open an Obsidian vault or any folder of Markdown maps.").weak());
    ui.add_space(8.0);
    if ui.add(egui::Button::new(omarchy::ui_body("Open folder as vault…")).rounding(6.0)).clicked() {
        app.open_vault_dialog(&ctx);
    }

    let discovered = Arc::clone(&app.vault.discovered);
    if !discovered.is_empty() {
        ui.add_space(12.0);
        ui.separator();
        ui.add_space(4.0);
        ui.label(omarchy::ui_small("Obsidian vaults").strong());
        ui.add_space(4.0);
        for v in discovered.iter() {
            let label = if v.open { format!("{} (active)", v.name) } else { v.name.clone() };
            let r = ui
                .add(
                    egui::Button::new(omarchy::ui_body(label))
                        .wrap_mode(egui::TextWrapMode::Truncate)
                        .frame(false)
                        .rounding(4.0),
                )
                .on_hover_text(v.path.display().to_string());
            if r.clicked() {
                app.vault.open_vault(v.path.clone());
                if let Some(p) = app.tab().path.clone() {
                    app.vault.reveal_file(&p);
                }
            }
        }
    }
}

enum TreeAction {
    OpenFile(PathBuf),
    LinkSelectedTo(PathBuf),
    CopyWikilink(PathBuf),
    PromptNewMap(PathBuf),
    PromptNewFolder(PathBuf),
    PromptRename(PathBuf),
    PromptDelete(PathBuf, bool),
}

struct TreeCtx<'a> {
    filter: &'a str,
    active_path: Option<&'a Path>,
    dirty: bool,
    accent: egui::Color32,
}

fn show_vault_explorer(app: &mut App, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    let tree = Arc::clone(app.vault.tree.as_ref().unwrap());
    let vault_name = &tree.name;
    let vault_root = &tree.root;
    let panel_w = ui.available_width().max(100.0);
    ui.set_max_width(panel_w);
    let rounding = egui::Rounding::same(5.0);

    // Row 1: right-to-left-first so collapse arrow never overflows, vault switcher takes remaining width.
    let mut open_vault_dlg = false;
    let mut switch_vault: Option<PathBuf> = None;
    let mut close_vault = false;
    let discovered = Arc::clone(&app.vault.discovered);
    ui.allocate_ui_with_layout(
        Vec2::new(panel_w, 24.0),
        egui::Layout::right_to_left(egui::Align::Center),
        |ui| {
            if icons::icon_button(ui, Vec2::new(22.0, 22.0), true, false, rounding, |p, c, col| {
                icons::paint_arrow_left(p, c, 10.0, col);
            })
            .on_hover_text("Hide vault panel (Ctrl+Shift+B)")
            .clicked()
            {
                app.show_vault_panel = false;
            }
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                let rem = ui.available_width().max(36.0);
                ui.set_max_width(rem);
                let title_font = omarchy::font_id(omarchy::UI_FONT_SECTION, true, false, false);
                icons::dropdown_menu_button(
                    ui,
                    vault_name,
                    title_font,
                    rem,
                    egui::Rounding::same(6.0),
                    |ui| {
                        ui.label(omarchy::ui_small(vault_root.display().to_string()).weak());
                        ui.separator();
                        if ui.button("Open folder as vault…").clicked() {
                            ui.close_menu();
                            open_vault_dlg = true;
                        }
                        if !discovered.is_empty() {
                            ui.separator();
                            ui.label(omarchy::ui_small("Obsidian vaults").weak());
                            for v in discovered.iter() {
                                if ui.selectable_label(&v.path == vault_root, &v.name).clicked() {
                                    ui.close_menu();
                                    switch_vault = Some(v.path.clone());
                                }
                            }
                        }
                        ui.separator();
                        if ui.button("Close vault").clicked() {
                            ui.close_menu();
                            close_vault = true;
                        }
                    },
                )
                .on_hover_text(vault_root.display().to_string());
            });
        },
    );
    if open_vault_dlg {
        app.open_vault_dialog(&ctx);
    }
    if let Some(p) = switch_vault {
        app.vault.open_vault(p);
    }
    if close_vault {
        app.vault.close_vault();
    }

    // Row 2: uniform action bar that wraps gracefully at narrow widths.
    ui.add_space(2.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
        let action_btn = |label: &str| egui::Button::new(omarchy::ui_small(label)).rounding(5.0);
        if ui.add(action_btn("+ Map")).on_hover_text("New map (.md)").clicked() {
            let dir = app.vault.selected_folder.clone().unwrap_or_else(|| vault_root.clone());
            app.vault.prompt = Some(VaultPrompt::NewMap { dir, name: String::new(), first_frame: true });
        }
        if ui.add(action_btn("+ Folder")).on_hover_text("New folder").clicked() {
            let dir = app.vault.selected_folder.clone().unwrap_or_else(|| vault_root.clone());
            app.vault.prompt = Some(VaultPrompt::NewFolder { dir, name: String::new(), first_frame: true });
        }
        let any_open = !app.vault.expanded.is_empty();
        if ui
            .add(action_btn(if any_open { "Collapse" } else { "Expand" }))
            .on_hover_text(if any_open { "Collapse all folders" } else { "Expand all folders" })
            .clicked()
        {
            if any_open {
                app.vault.expanded.clear();
            } else if let Some(t) = &app.vault.tree {
                let mut all = HashSet::new();
                collect_folder_paths(&t.entries, &mut all);
                app.vault.expanded = all;
            }
        }
        if ui.add(action_btn("Refresh")).on_hover_text("Refresh vault files").clicked() {
            app.vault.refresh();
        }
    });

    ui.add_space(3.0);
    ui.allocate_ui_with_layout(
        Vec2::new(panel_w, 22.0),
        egui::Layout::right_to_left(egui::Align::Center),
        |ui| {
            if !app.vault.filter.is_empty() && ui.small_button("×").on_hover_text("Clear filter").clicked() {
                app.vault.filter.clear();
            }
            let w = (ui.available_width() - 2.0).max(40.0);
            ui.add(egui::TextEdit::singleline(&mut app.vault.filter).desired_width(w).hint_text("Filter files…"));
        },
    );
    ui.separator();

    let Some(tree) = app.vault.tree.as_ref().map(Arc::clone) else { return };
    let filter = app.vault.filter.trim().to_lowercase();
    let active_path = app.tab().path.clone();
    let tctx = TreeCtx { filter: &filter, active_path: active_path.as_deref(), dirty: app.dirty(), accent: app.accent() };
    let mut action: Option<TreeAction> = None;

    egui::ScrollArea::vertical()
        .id_salt("vault_scroll")
        .max_width(panel_w)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let row_w = ui.available_width().max(80.0);
            ui.set_max_width(row_w);
            ui.spacing_mut().item_spacing.y = 2.0;
            if tree.entries.is_empty() {
                ui.add_space(8.0);
                ui.label(omarchy::ui_body("No maps in this folder yet. Click + Map to create one.").weak());
            } else {
                render_entries(
                    ui,
                    &tree.entries,
                    0,
                    &tctx,
                    &mut app.vault.expanded,
                    &mut app.vault.selected_folder,
                    &mut action,
                );
            }
        });

    if let Some(act) = action {
        match act {
            TreeAction::OpenFile(p) => {
                app.open_file_at(p, None);
            }
            TreeAction::LinkSelectedTo(p) => {
                let wl = vault::wikilink_for_file(&p, app.vault.root(), &app.vault.files);
                let sel = app.tab().selected.clone();
                app.tab_mut().ed.set_link(&sel, &wl);
                app.set_status(&ctx, format!("Linked topic to {wl}"));
            }
            TreeAction::CopyWikilink(p) => {
                let wl = vault::wikilink_for_file(&p, app.vault.root(), &app.vault.files);
                ctx.copy_text(wl.clone());
                app.set_status(&ctx, format!("Copied {wl}"));
            }
            TreeAction::PromptNewMap(dir) => {
                app.vault.prompt = Some(VaultPrompt::NewMap { dir, name: String::new(), first_frame: true });
            }
            TreeAction::PromptNewFolder(dir) => {
                app.vault.prompt = Some(VaultPrompt::NewFolder { dir, name: String::new(), first_frame: true });
            }
            TreeAction::PromptRename(path) => {
                let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                app.vault.prompt = Some(VaultPrompt::Rename { path, name, first_frame: true });
            }
            TreeAction::PromptDelete(path, is_dir) => {
                app.vault.prompt = Some(VaultPrompt::DeleteConfirm { path, is_dir });
            }
        }
    }
}

fn collect_folder_paths(entries: &[VaultEntry], out: &mut HashSet<PathBuf>) {
    for e in entries {
        if let VaultEntry::Folder { path, children, .. } = e {
            out.insert(path.clone());
            collect_folder_paths(children, out);
        }
    }
}

fn entry_matches(entry: &VaultEntry, filter: &str) -> bool {
    if filter.is_empty() {
        return true;
    }
    match entry {
        VaultEntry::File { name, display_name, .. } => {
            display_name.to_lowercase().contains(filter) || name.to_lowercase().contains(filter)
        }
        VaultEntry::Folder { name, children, .. } => {
            name.to_lowercase().contains(filter) || children.iter().any(|c| entry_matches(c, filter))
        }
    }
}

fn render_entries(
    ui: &mut egui::Ui,
    entries: &[VaultEntry],
    depth: usize,
    tctx: &TreeCtx<'_>,
    expanded: &mut HashSet<PathBuf>,
    selected_folder: &mut Option<PathBuf>,
    action: &mut Option<TreeAction>,
) {
    let indent_step = 14.0;
    let row_h = ui.spacing().interact_size.y;
    let guide_color = ui.visuals().widgets.noninteractive.bg_stroke.color;
    let hover_bg = ui.visuals().widgets.hovered.weak_bg_fill;

    for entry in entries {
        if !entry_matches(entry, tctx.filter) {
            continue;
        }
        match entry {
            VaultEntry::Folder { name, path, children } => {
                let is_open = !tctx.filter.is_empty() || expanded.contains(path);
                let total_w = ui.available_width();
                let (row_rect, resp) = ui.allocate_exact_size(Vec2::new(total_w, row_h), egui::Sense::click());
                if resp.hovered() {
                    ui.painter().rect_filled(row_rect, 4.0, hover_bg);
                }
                paint_indent_guides(ui.painter(), row_rect, depth, indent_step, guide_color);

                let chevron_center = egui::pos2(
                    (row_rect.left() + depth as f32 * indent_step + 9.0).min(row_rect.right() - 4.0),
                    row_rect.center().y,
                );
                let icon_col = if resp.hovered() {
                    ui.visuals().strong_text_color()
                } else {
                    ui.visuals().weak_text_color()
                };
                if is_open {
                    icons::paint_chevron_down(ui.painter(), chevron_center, 8.0, icon_col);
                } else {
                    icons::paint_chevron_right(ui.painter(), chevron_center, 8.0, icon_col);
                }

                let text_left = (row_rect.left() + depth as f32 * indent_step + 18.0).min(row_rect.right());
                let text_rect = egui::Rect::from_min_max(egui::pos2(text_left, row_rect.top()), row_rect.max);
                ui.allocate_new_ui(
                    egui::UiBuilder::new().max_rect(text_rect).layout(egui::Layout::left_to_right(egui::Align::Center)),
                    |ui| {
                        ui.set_clip_rect(text_rect.intersect(ui.clip_rect()));
                        ui.add(
                            egui::Label::new(omarchy::ui_bold(name))
                                .truncate()
                                .selectable(false),
                        );
                    },
                );

                let resp = resp.on_hover_text(name);
                if resp.clicked() {
                    if !expanded.remove(path) {
                        expanded.insert(path.clone());
                    }
                    *selected_folder = Some(path.clone());
                }
                resp.context_menu(|ui| {
                    if ui.button("New map here…").clicked() {
                        *action = Some(TreeAction::PromptNewMap(path.clone()));
                        ui.close_menu();
                    }
                    if ui.button("New subfolder…").clicked() {
                        *action = Some(TreeAction::PromptNewFolder(path.clone()));
                        ui.close_menu();
                    }
                    ui.separator();
                    if ui.button("Rename…").clicked() {
                        *action = Some(TreeAction::PromptRename(path.clone()));
                        ui.close_menu();
                    }
                    if ui.button("Delete folder…").clicked() {
                        *action = Some(TreeAction::PromptDelete(path.clone(), true));
                        ui.close_menu();
                    }
                });
                if is_open {
                    render_entries(ui, children, depth + 1, tctx, expanded, selected_folder, action);
                }
            }
            VaultEntry::File { display_name, path, format, .. } => {
                let is_active = tctx.active_path.is_some_and(|p| p == path.as_path());
                let total_w = ui.available_width();
                let (row_rect, resp) = ui.allocate_exact_size(Vec2::new(total_w, row_h), egui::Sense::click());
                if is_active {
                    ui.painter().rect_filled(row_rect, 4.0, tctx.accent.gamma_multiply(0.14));
                    ui.painter().line_segment(
                        [
                            egui::pos2(row_rect.left() + 1.5, row_rect.top() + 2.0),
                            egui::pos2(row_rect.left() + 1.5, row_rect.bottom() - 2.0),
                        ],
                        Stroke::new(2.5_f32, tctx.accent),
                    );
                } else if resp.hovered() {
                    ui.painter().rect_filled(row_rect, 4.0, hover_bg);
                }
                paint_indent_guides(ui.painter(), row_rect, depth, indent_step, guide_color);

                // Reserve exact right-hand space for non-Markdown format badges so
                // long filenames always truncate cleanly before the badge.
                let badge = (*format != Format::Markdown)
                    .then(|| path.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_uppercase()))
                    .flatten();
                let badge_galley = badge.as_deref().map(|ext| {
                    let rt = omarchy::ui_small(ext).weak();
                    egui::WidgetText::from(rt).into_galley(
                        ui,
                        Some(egui::TextWrapMode::Extend),
                        f32::INFINITY,
                        egui::TextStyle::Small,
                    )
                });
                let badge_reserve = badge_galley.as_ref().map(|g| g.size().x + 10.0).unwrap_or(0.0);

                let text_left = (row_rect.left() + depth as f32 * indent_step + 18.0).min(row_rect.right());
                let text_right = (row_rect.right() - badge_reserve - 4.0).max(text_left);
                let text_rect = egui::Rect::from_min_max(
                    egui::pos2(text_left, row_rect.top()),
                    egui::pos2(text_right, row_rect.bottom()),
                );

                let prefix = if is_active && tctx.dirty { "• " } else { "" };
                let label_text = format!("{prefix}{display_name}");
                let text = if is_active { omarchy::ui_bold(label_text) } else { omarchy::ui_body(label_text) };
                ui.allocate_new_ui(
                    egui::UiBuilder::new().max_rect(text_rect).layout(egui::Layout::left_to_right(egui::Align::Center)),
                    |ui| {
                        ui.set_clip_rect(text_rect.intersect(ui.clip_rect()));
                        ui.add(egui::Label::new(text).truncate().selectable(false));
                    },
                );

                if let Some(galley) = badge_galley {
                    let g_size = galley.size();
                    let pos = egui::pos2(row_rect.right() - g_size.x - 4.0, row_rect.center().y - g_size.y * 0.5);
                    ui.painter().galley(pos, galley, ui.visuals().weak_text_color());
                }

                let resp = resp.on_hover_text(display_name);
                if resp.clicked() {
                    if let Some(parent) = path.parent() {
                        *selected_folder = Some(parent.to_path_buf());
                    }
                    *action = Some(TreeAction::OpenFile(path.clone()));
                }
                resp.context_menu(|ui| {
                    if ui.button("Open").clicked() {
                        *action = Some(TreeAction::OpenFile(path.clone()));
                        ui.close_menu();
                    }
                    if ui.button("Link selected topic to this map").clicked() {
                        *action = Some(TreeAction::LinkSelectedTo(path.clone()));
                        ui.close_menu();
                    }
                    if ui.button("Copy [[wikilink]]").clicked() {
                        *action = Some(TreeAction::CopyWikilink(path.clone()));
                        ui.close_menu();
                    }
                    ui.separator();
                    if ui.button("Rename…").clicked() {
                        *action = Some(TreeAction::PromptRename(path.clone()));
                        ui.close_menu();
                    }
                    if ui.button("Delete…").clicked() {
                        *action = Some(TreeAction::PromptDelete(path.clone(), false));
                        ui.close_menu();
                    }
                });
            }
        }
    }
}

fn paint_indent_guides(painter: &egui::Painter, row_rect: egui::Rect, depth: usize, step: f32, color: egui::Color32) {
    for d in 0..depth {
        let x = row_rect.left() + d as f32 * step + 5.0;
        painter.line_segment([egui::pos2(x, row_rect.top()), egui::pos2(x, row_rect.bottom())], Stroke::new(1.0_f32, color));
    }
}

// ---- shared modal helpers ---------------------------------------------------

enum ModalDecision {
    Pending,
    Confirm,
    Cancel,
}

fn text_prompt_modal(
    ctx: &egui::Context,
    title: &str,
    subtitle: Option<&str>,
    hint: &str,
    confirm_label: &str,
    buf: &mut String,
    first_frame: &mut bool,
) -> ModalDecision {
    let mut dec = ModalDecision::Pending;
    egui::Window::new(title)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
        .show(ctx, |ui| {
            if let Some(sub) = subtitle {
                ui.label(RichText::new(sub).weak().small());
                ui.add_space(4.0);
            }
            let r = ui.add(egui::TextEdit::singleline(buf).desired_width(260.0).hint_text(hint));
            if *first_frame {
                r.request_focus();
                *first_frame = false;
            }
            if ui.input(|i| i.key_pressed(Key::Enter)) {
                dec = ModalDecision::Confirm;
            } else if ui.input(|i| i.key_pressed(Key::Escape)) {
                dec = ModalDecision::Cancel;
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button(confirm_label).clicked() {
                    dec = ModalDecision::Confirm;
                }
                if ui.button("Cancel").clicked() {
                    dec = ModalDecision::Cancel;
                }
            });
        });
    dec
}

fn confirm_modal(
    ctx: &egui::Context,
    title: &str,
    body: &str,
    subtitle: Option<&str>,
    confirm_label: &str,
    enter_confirms: bool,
) -> ModalDecision {
    let mut dec = ModalDecision::Pending;
    egui::Window::new(title)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
        .show(ctx, |ui| {
            ui.label(body);
            if let Some(sub) = subtitle {
                ui.weak(sub);
            }
            if enter_confirms && ui.input(|i| i.key_pressed(Key::Enter)) {
                dec = ModalDecision::Confirm;
            } else if ui.input(|i| i.key_pressed(Key::Escape)) {
                dec = ModalDecision::Cancel;
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button(confirm_label).clicked() {
                    dec = ModalDecision::Confirm;
                }
                if ui.button("Cancel").clicked() {
                    dec = ModalDecision::Cancel;
                }
            });
        });
    dec
}

/// Creates a blank `.md` map with `# <title>`, refreshes the vault tree, and opens it.
fn create_and_open_map(app: &mut App, _ctx: &egui::Context, target: PathBuf, title: &str, heading: Option<String>) {
    if let Some(parent) = target.parent() {
        if let Err(e) = std::fs::create_dir_all(parent) {
            app.error = Some(format!("Could not create {}:\n{e}", target.display()));
            return;
        }
    }
    if let Err(e) = std::fs::write(&target, format!("# {title}\n")) {
        app.error = Some(format!("Could not create {}:\n{e}", target.display()));
        return;
    }
    app.vault.refresh();
    app.vault.reveal_file(&target);
    app.open_file_at(target, heading);
}

fn filter_vault_files(files: &[VaultFileRef], query_lower: &str, limit: usize) -> Vec<VaultFileRef> {
    files
        .iter()
        .filter(|f| {
            query_lower.is_empty()
                || f.display_name.to_lowercase().contains(query_lower)
                || f.rel_path.to_lowercase().contains(query_lower)
        })
        .take(limit)
        .cloned()
        .collect()
}

/// Handles Escape / Up / Down for a keyboard-driven picker modal. Returns `true` to close.
fn handle_picker_nav(ctx: &egui::Context, selected: &mut usize, total: usize) -> bool {
    if total == 0 {
        *selected = 0;
    } else if *selected >= total {
        *selected = total - 1;
    }
    if ctx.input(|i| i.key_pressed(Key::Escape)) {
        return true;
    }
    if total > 0 {
        if ctx.input(|i| i.key_pressed(Key::ArrowDown)) {
            *selected = (*selected + 1) % total;
        } else if ctx.input(|i| i.key_pressed(Key::ArrowUp)) {
            *selected = (*selected + total - 1) % total;
        }
    }
    false
}

fn render_picker_matches(ui: &mut egui::Ui, matches: &[VaultFileRef], selected: usize, enter: bool) -> Option<usize> {
    let mut picked = None;
    for (idx, f) in matches.iter().enumerate() {
        let sel = idx == selected;
        let clicked = ui
            .horizontal(|ui| {
                let b = ui.selectable_label(sel, &f.display_name);
                if f.rel_path != format!("{}.md", f.display_name) {
                    ui.weak(&f.rel_path);
                }
                b.clicked()
            })
            .inner;
        if clicked || (enter && sel) {
            picked = Some(idx);
        }
    }
    picked
}

// ---- modals: prompts, Quick Switcher, Link-to-Map picker -------------------

pub fn show_modals(app: &mut App, ctx: &egui::Context) {
    show_prompt(app, ctx);
    show_quick_switcher(app, ctx);
    show_link_picker(app, ctx);
}

fn show_prompt(app: &mut App, ctx: &egui::Context) {
    let Some(mut prompt) = app.vault.prompt.take() else { return };

    match &mut prompt {
        VaultPrompt::NewMap { dir, name, first_frame } => {
            let sub = dir.display().to_string();
            match text_prompt_modal(ctx, "New map", Some(&sub), "Map name", "Create", name, first_frame) {
                ModalDecision::Pending => app.vault.prompt = Some(prompt),
                ModalDecision::Cancel => {}
                ModalDecision::Confirm => {
                    let raw = name.trim().to_string();
                    if !raw.is_empty() {
                        let filename = if raw.ends_with(".md") || raw.ends_with(".markdown") {
                            raw
                        } else {
                            format!("{raw}.md")
                        };
                        let target = dir.join(&filename);
                        if target.exists() {
                            app.open_file_at(target, None);
                        } else {
                            let title = Path::new(&filename).file_stem().and_then(|s| s.to_str()).unwrap_or("Central Topic");
                            create_and_open_map(app, ctx, target, title, None);
                        }
                    }
                }
            }
        }
        VaultPrompt::NewFolder { dir, name, first_frame } => {
            let sub = dir.display().to_string();
            match text_prompt_modal(ctx, "New folder", Some(&sub), "Folder name", "Create", name, first_frame) {
                ModalDecision::Pending => app.vault.prompt = Some(prompt),
                ModalDecision::Cancel => {}
                ModalDecision::Confirm => {
                    let raw = name.trim().to_string();
                    if !raw.is_empty() {
                        let target = dir.join(raw);
                        if let Err(e) = std::fs::create_dir_all(&target) {
                            app.error = Some(format!("Could not create folder:\n{e}"));
                        } else {
                            app.vault.expanded.insert(dir.clone());
                            app.vault.expanded.insert(target);
                            app.vault.refresh();
                        }
                    }
                }
            }
        }
        VaultPrompt::Rename { path, name, first_frame } => {
            match text_prompt_modal(ctx, "Rename", None, "", "Rename", name, first_frame) {
                ModalDecision::Pending => app.vault.prompt = Some(prompt),
                ModalDecision::Cancel => {}
                ModalDecision::Confirm => {
                    let new_name = name.trim().to_string();
                    if !new_name.is_empty() {
                        if let Some(parent) = path.parent() {
                            let new_path = parent.join(new_name);
                            if new_path != *path {
                                if let Err(e) = std::fs::rename(&*path, &new_path) {
                                    app.error = Some(format!("Could not rename:\n{e}"));
                                } else {
                                    for t in &mut app.open_tabs {
                                        if t.path.as_deref() == Some(path.as_path()) {
                                            t.path = Some(new_path.clone());
                                        }
                                    }
                                    app.vault.refresh();
                                    app.vault.reveal_file(&new_path);
                                }
                            }
                        }
                    }
                }
            }
        }
        VaultPrompt::DeleteConfirm { path, is_dir } => {
            let label = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            let what = if *is_dir { "folder and everything inside it" } else { "file" };
            let body = format!("Delete {what} \"{label}\"?");
            match confirm_modal(ctx, "Delete", &body, None, "Delete", false) {
                ModalDecision::Pending => app.vault.prompt = Some(prompt),
                ModalDecision::Cancel => {}
                ModalDecision::Confirm => {
                    let res = if *is_dir { std::fs::remove_dir_all(&*path) } else { std::fs::remove_file(&*path) };
                    if let Err(e) = res {
                        app.error = Some(format!("Could not delete:\n{e}"));
                    } else {
                        for t in &mut app.open_tabs {
                            if t.path.as_ref().is_some_and(|p| p == path || p.starts_with(&*path)) {
                                t.path = None;
                            }
                        }
                        app.vault.refresh();
                    }
                }
            }
        }
        VaultPrompt::CreateLinkedMap { path, heading } => {
            let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            let body = format!("\"{name}\" does not exist yet.");
            let sub = path.display().to_string();
            match confirm_modal(ctx, "Create linked map", &body, Some(&sub), "Create & open", true) {
                ModalDecision::Pending => app.vault.prompt = Some(prompt),
                ModalDecision::Cancel => {}
                ModalDecision::Confirm => {
                    let title = path.file_stem().and_then(|s| s.to_str()).unwrap_or("Central Topic").to_string();
                    create_and_open_map(app, ctx, path.clone(), &title, heading.clone());
                }
            }
        }
    }
}

fn show_quick_switcher(app: &mut App, ctx: &egui::Context) {
    let Some(mut qs) = app.vault.quick_switcher.take() else { return };
    if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::P)) {
        return;
    }
    let q = qs.query.trim().to_string();
    let q_low = q.to_lowercase();
    let matches = filter_vault_files(&app.vault.files, &q_low, 25);
    let can_create = !q_low.is_empty()
        && app.vault.root().is_some()
        && !matches.iter().any(|f| f.display_name.to_lowercase() == q_low);
    let total = matches.len() + usize::from(can_create);

    let mut close = handle_picker_nav(ctx, &mut qs.selected, total);
    let mut window_open = true;
    let mut open_path: Option<PathBuf> = None;
    let mut create_name: Option<String> = None;

    egui::Window::new("Quick switcher")
        .open(&mut window_open)
        .collapsible(false)
        .resizable(false)
        .default_width(420.0)
        .anchor(egui::Align2::CENTER_TOP, Vec2::new(0.0, 80.0))
        .show(ctx, |ui| {
            let r = ui.add(
                egui::TextEdit::singleline(&mut qs.query)
                    .desired_width(f32::INFINITY)
                    .hint_text("Type a map name to open or create…"),
            );
            if qs.first_frame {
                r.request_focus();
                qs.first_frame = false;
            }
            if r.changed() {
                qs.selected = 0;
            }
            let enter = ui.input(|i| i.key_pressed(Key::Enter));
            ui.add_space(4.0);
            if app.vault.tree.is_none() {
                ui.weak("Open a vault first (Ctrl+Shift+O) to switch between maps.");
            } else {
                egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                    if let Some(idx) = render_picker_matches(ui, &matches, qs.selected, enter) {
                        open_path = Some(matches[idx].path.clone());
                        close = true;
                    }
                    if can_create {
                        let sel = qs.selected == matches.len();
                        let label = format!("+ Create \"{q}.md\"");
                        if ui.selectable_label(sel, RichText::new(label).italics()).clicked() || (enter && sel) {
                            create_name = Some(q.clone());
                            close = true;
                        }
                    }
                    if total == 0 {
                        ui.weak("No matching maps.");
                    }
                });
            }
        });

    if let Some(p) = open_path {
        app.open_file_at(p, None);
    } else if let Some(name) = create_name {
        if let Some(root) = app.vault.root().map(Path::to_path_buf) {
            create_and_open_map(app, ctx, root.join(format!("{name}.md")), &name, None);
        }
    }

    if !close && window_open {
        app.vault.quick_switcher = Some(qs);
    }
}

fn show_link_picker(app: &mut App, ctx: &egui::Context) {
    let Some(mut lp) = app.vault.link_picker.take() else { return };
    if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::L)) {
        return;
    }
    let Some(topic) = app.tab().ed.topic(&lp.topic_id).cloned() else { return };

    let q = lp.picker.query.trim().to_string();
    let q_low = q.to_lowercase();
    let matches = filter_vault_files(&app.vault.files, &q_low, 20);
    let is_url = vault::is_external_url(&q);
    let custom_option = !q.is_empty() && (is_url || !matches.iter().any(|f| f.display_name.to_lowercase() == q_low));
    let total = matches.len() + usize::from(custom_option);

    let mut close = handle_picker_nav(ctx, &mut lp.picker.selected, total);
    let mut window_open = true;
    let mut chosen_link: Option<String> = None;

    egui::Window::new("Link topic to map or URL")
        .open(&mut window_open)
        .collapsible(false)
        .resizable(false)
        .default_width(420.0)
        .anchor(egui::Align2::CENTER_TOP, Vec2::new(0.0, 90.0))
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.weak("Topic:");
                ui.strong(&topic.title);
                if topic.link.is_some() {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("Remove link").clicked() {
                            app.tab_mut().ed.set_link(&lp.topic_id, "");
                            close = true;
                        }
                    });
                }
            });
            ui.add_space(4.0);
            let r = ui.add(
                egui::TextEdit::singleline(&mut lp.picker.query)
                    .desired_width(f32::INFINITY)
                    .hint_text("Search vault maps, type a new map name, or paste https://…"),
            );
            if lp.picker.first_frame {
                r.request_focus();
                lp.picker.first_frame = false;
            }
            if r.changed() {
                lp.picker.selected = 0;
            }
            let enter = ui.input(|i| i.key_pressed(Key::Enter));
            ui.add_space(4.0);
            egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                if let Some(idx) = render_picker_matches(ui, &matches, lp.picker.selected, enter) {
                    chosen_link = Some(vault::wikilink_for_file(&matches[idx].path, app.vault.root(), &app.vault.files));
                    close = true;
                }
                if custom_option {
                    let sel = lp.picker.selected == matches.len();
                    let formatted = if is_url || (q.starts_with("[[") && q.ends_with("]]")) {
                        q.clone()
                    } else {
                        format!("[[{q}]]")
                    };
                    let label = if is_url {
                        format!("Link to URL: {formatted}")
                    } else {
                        format!("Link to map: {formatted}")
                    };
                    if ui.selectable_label(sel, RichText::new(label).italics()).clicked() || (enter && sel) {
                        chosen_link = Some(formatted);
                        close = true;
                    }
                }
                if total == 0 {
                    ui.weak("Type a map name or URL, or open a vault (Ctrl+Shift+O) to browse maps.");
                }
            });
        });

    if let Some(link) = chosen_link {
        app.tab_mut().ed.set_link(&lp.topic_id, &link);
        app.set_status(ctx, format!("Linked topic to {link}"));
    }
    if !close && window_open {
        app.vault.link_picker = Some(lp);
    }
}
