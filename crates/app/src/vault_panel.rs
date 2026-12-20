//! Obsidian-style vault file explorer sidebar, Quick Switcher (Ctrl+P),
//! Link-to-Map picker (Ctrl+L), and file/folder prompts.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use bw_core::io::Format;
use bw_core::model::TopicId;
use bw_core::vault::{self, Backlink, ObsidianVault, VaultEntry, VaultFileRef, VaultTree};
use eframe::egui::{self, Key, RichText, Stroke, Vec2};

use crate::{App, Pending};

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
    pub tree: Option<VaultTree>,
    pub files: Vec<VaultFileRef>,
    pub discovered: Vec<ObsidianVault>,
    pub expanded: HashSet<PathBuf>,
    pub filter: String,
    pub selected_folder: Option<PathBuf>,
    pub backlinks: Vec<Backlink>,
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
            discovered: vault::discover_obsidian_vaults(),
            expanded: HashSet::new(),
            filter: String::new(),
            selected_folder: None,
            backlinks: Vec::new(),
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
        self.tree = Some(tree);
        self.backlinks_for = None;
        self.backlinks.clear();
    }

    pub fn close_vault(&mut self) {
        self.tree = None;
        self.files.clear();
        self.expanded.clear();
        self.selected_folder = None;
        self.backlinks.clear();
        self.backlinks_for = None;
        self.filter.clear();
    }

    pub fn refresh(&mut self) {
        if let Some(root) = self.root().map(Path::to_path_buf) {
            if root.is_dir() {
                let tree = VaultTree::scan(&root);
                self.files = tree.all_files();
                self.tree = Some(tree);
                self.backlinks_for = None;
            }
        }
        self.discovered = vault::discover_obsidian_vaults();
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
            self.backlinks.clear();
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
            .unwrap_or_default();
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
}

// ---- sidebar ----------------------------------------------------------------

pub fn show_sidebar(app: &mut App, ctx: &egui::Context) {
    if !app.show_vault_panel {
        egui::SidePanel::left("vault_closed").resizable(false).exact_width(30.0).show(ctx, |ui| {
            ui.add_space(4.0);
            if ui.button("»").on_hover_text("Show vault files (Ctrl+B)").clicked() {
                app.show_vault_panel = true;
            }
        });
        return;
    }

    egui::SidePanel::left("vault")
        .resizable(true)
        .default_width(240.0)
        .min_width(175.0)
        .max_width(450.0)
        .show(ctx, |ui| {
            if app.vault.tree.is_some() {
                show_vault_explorer(app, ui);
            } else {
                show_empty_vault_state(app, ui);
            }
        });
}

fn show_empty_vault_state(app: &mut App, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    ui.horizontal(|ui| {
        ui.strong("Vault");
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.button("«").on_hover_text("Hide vault panel (Ctrl+B)").clicked() {
                app.show_vault_panel = false;
            }
        });
    });
    ui.separator();
    ui.add_space(6.0);
    ui.weak("Open an Obsidian vault or any folder of Markdown maps.");
    ui.add_space(8.0);
    if ui.button("Open folder as vault…").clicked() {
        app.open_vault_dialog(&ctx);
    }

    let discovered = app.vault.discovered.clone();
    if !discovered.is_empty() {
        ui.add_space(12.0);
        ui.separator();
        ui.add_space(4.0);
        ui.label(RichText::new("Obsidian vaults").strong().small());
        ui.add_space(4.0);
        for v in discovered {
            let label = if v.open { format!("{} (active)", v.name) } else { v.name.clone() };
            if ui.selectable_label(false, label).on_hover_text(v.path.display().to_string()).clicked() {
                app.vault.open_vault(v.path);
                if let Some(p) = app.path.clone() {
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
    let (vault_name, vault_root) = {
        let t = app.vault.tree.as_ref().unwrap();
        (t.name.clone(), t.root.clone())
    };

    ui.horizontal(|ui| {
        ui.menu_button(RichText::new(format!("{vault_name} ▾")).strong(), |ui| {
            ui.label(RichText::new(vault_root.display().to_string()).weak().small());
            ui.separator();
            if ui.button("Open folder as vault…").clicked() {
                ui.close_menu();
                app.open_vault_dialog(&ctx);
            }
            let discovered = app.vault.discovered.clone();
            if !discovered.is_empty() {
                ui.separator();
                ui.label(RichText::new("Obsidian vaults").weak().small());
                for v in discovered {
                    if ui.selectable_label(v.path == vault_root, &v.name).clicked() {
                        ui.close_menu();
                        app.vault.open_vault(v.path);
                    }
                }
            }
            ui.separator();
            if ui.button("Close vault").clicked() {
                ui.close_menu();
                app.vault.close_vault();
            }
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.small_button("«").on_hover_text("Hide vault panel (Ctrl+B)").clicked() {
                app.show_vault_panel = false;
            }
            if ui.small_button("↻").on_hover_text("Refresh files").clicked() {
                app.vault.refresh();
            }
            let any_open = !app.vault.expanded.is_empty();
            if ui
                .small_button(if any_open { "⊟" } else { "⊞" })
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
            if ui.small_button("📁+").on_hover_text("New folder").clicked() {
                let dir = app.vault.selected_folder.clone().unwrap_or_else(|| vault_root.clone());
                app.vault.prompt = Some(VaultPrompt::NewFolder { dir, name: String::new(), first_frame: true });
            }
            if ui.small_button("+").on_hover_text("New map (.md)").clicked() {
                let dir = app.vault.selected_folder.clone().unwrap_or_else(|| vault_root.clone());
                app.vault.prompt = Some(VaultPrompt::NewMap { dir, name: String::new(), first_frame: true });
            }
        });
    });

    ui.add_space(2.0);
    ui.horizontal(|ui| {
        let w = (ui.available_width() - if app.vault.filter.is_empty() { 0.0 } else { 22.0 }).max(40.0);
        ui.add(egui::TextEdit::singleline(&mut app.vault.filter).desired_width(w).hint_text("Filter files…"));
        if !app.vault.filter.is_empty() && ui.small_button("×").on_hover_text("Clear filter").clicked() {
            app.vault.filter.clear();
        }
    });
    ui.separator();

    let entries = app.vault.tree.as_ref().map(|t| t.entries.clone()).unwrap_or_default();
    let filter = app.vault.filter.trim().to_lowercase();
    let active_path = app.path.clone();
    let tctx = TreeCtx { filter: &filter, active_path: active_path.as_deref(), dirty: app.dirty(), accent: app.accent() };
    let mut action: Option<TreeAction> = None;

    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        if entries.is_empty() {
            ui.add_space(8.0);
            ui.weak("No maps in this folder yet. Click + to create one.");
        } else {
            render_entries(ui, &entries, 0, &tctx, &mut app.vault.expanded, &mut app.vault.selected_folder, &mut action);
        }
    });

    if let Some(act) = action {
        match act {
            TreeAction::OpenFile(p) => {
                if app.path.as_deref() != Some(p.as_path()) {
                    app.guard(&ctx, Pending::OpenPath { path: p, heading: None });
                }
            }
            TreeAction::LinkSelectedTo(p) => {
                let wl = vault::wikilink_for_file(&p, app.vault.root(), &app.vault.files);
                let sel = app.selected.clone();
                app.ed.set_link(&sel, &wl);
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
    let guide_color = ui.visuals().widgets.noninteractive.bg_stroke.color;

    for entry in entries {
        if !entry_matches(entry, tctx.filter) {
            continue;
        }
        match entry {
            VaultEntry::Folder { name, path, children } => {
                let is_open = !tctx.filter.is_empty() || expanded.contains(path);
                let r = ui
                    .horizontal(|ui| {
                        draw_indent_guides(ui, depth, indent_step, guide_color);
                        let chevron = if is_open { "▾" } else { "▸" };
                        ui.selectable_label(false, RichText::new(format!("{chevron}  {name}")).strong())
                    })
                    .inner;
                if r.clicked() {
                    if !expanded.remove(path) {
                        expanded.insert(path.clone());
                    }
                    *selected_folder = Some(path.clone());
                }
                r.context_menu(|ui| {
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
                let r = ui
                    .horizontal(|ui| {
                        draw_indent_guides(ui, depth, indent_step, guide_color);
                        ui.add_space(12.0);
                        let prefix = if is_active && tctx.dirty { "• " } else { "" };
                        let mut text = RichText::new(format!("{prefix}{display_name}"));
                        if is_active {
                            text = text.strong();
                        }
                        let resp = ui.selectable_label(is_active, text);
                        if *format != Format::Markdown {
                            if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
                                ui.label(RichText::new(ext.to_ascii_uppercase()).weak().small());
                            }
                        }
                        resp
                    })
                    .inner;
                if is_active {
                    let rect = r.rect;
                    ui.painter().line_segment(
                        [egui::pos2(rect.left() - 3.0, rect.top() + 2.0), egui::pos2(rect.left() - 3.0, rect.bottom() - 2.0)],
                        Stroke::new(2.0_f32, tctx.accent),
                    );
                }
                if r.clicked() {
                    if let Some(parent) = path.parent() {
                        *selected_folder = Some(parent.to_path_buf());
                    }
                    *action = Some(TreeAction::OpenFile(path.clone()));
                }
                r.context_menu(|ui| {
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

fn draw_indent_guides(ui: &mut egui::Ui, depth: usize, step: f32, color: egui::Color32) {
    if depth == 0 {
        return;
    }
    let start = ui.cursor().min;
    let h = ui.spacing().interact_size.y;
    for d in 0..depth {
        let x = start.x + d as f32 * step + 5.0;
        ui.painter().line_segment([egui::pos2(x, start.y), egui::pos2(x, start.y + h)], Stroke::new(1.0_f32, color));
    }
    ui.add_space(depth as f32 * step);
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
fn create_and_open_map(app: &mut App, ctx: &egui::Context, target: PathBuf, title: &str, heading: Option<String>) {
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
    app.guard(ctx, Pending::OpenPath { path: target, heading });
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
                            app.guard(ctx, Pending::OpenPath { path: target, heading: None });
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
                                    if app.path.as_deref() == Some(path.as_path()) {
                                        app.path = Some(new_path.clone());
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
                        if app.path.as_ref().is_some_and(|p| p == path || p.starts_with(&*path)) {
                            app.path = None;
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
    let q = qs.query.trim().to_string();
    let q_low = q.to_lowercase();
    let matches = filter_vault_files(&app.vault.files, &q_low, 25);
    let can_create = !q_low.is_empty()
        && app.vault.root().is_some()
        && !matches.iter().any(|f| f.display_name.to_lowercase() == q_low);
    let total = matches.len() + usize::from(can_create);

    let mut close = handle_picker_nav(ctx, &mut qs.selected, total);
    let mut open_path: Option<PathBuf> = None;
    let mut create_name: Option<String> = None;

    egui::Window::new("Quick switcher")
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
        app.guard(ctx, Pending::OpenPath { path: p, heading: None });
    } else if let Some(name) = create_name {
        if let Some(root) = app.vault.root().map(Path::to_path_buf) {
            create_and_open_map(app, ctx, root.join(format!("{name}.md")), &name, None);
        }
    }

    if !close {
        app.vault.quick_switcher = Some(qs);
    }
}

fn show_link_picker(app: &mut App, ctx: &egui::Context) {
    let Some(mut lp) = app.vault.link_picker.take() else { return };
    let Some(topic) = app.ed.topic(&lp.topic_id).cloned() else { return };

    let q = lp.picker.query.trim().to_string();
    let q_low = q.to_lowercase();
    let matches = filter_vault_files(&app.vault.files, &q_low, 20);
    let is_url = vault::is_external_url(&q);
    let custom_option = !q.is_empty() && (is_url || !matches.iter().any(|f| f.display_name.to_lowercase() == q_low));
    let total = matches.len() + usize::from(custom_option);

    let mut close = handle_picker_nav(ctx, &mut lp.picker.selected, total);
    let mut chosen_link: Option<String> = None;

    egui::Window::new("Link topic to map or URL")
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
                            app.ed.set_link(&lp.topic_id, "");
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
        app.ed.set_link(&lp.topic_id, &link);
        app.set_status(ctx, format!("Linked topic to {link}"));
    }
    if !close {
        app.vault.link_picker = Some(lp);
    }
}
