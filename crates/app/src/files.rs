//! New, open, save and export.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};

use bw_core::io::{self, Format};
use bw_core::model::Document;
use eframe::egui;

use crate::tabs::{self, MapTab, OpenSlot};
use crate::{App, Pending};

/// What to do when a background file dialog closes with a chosen path.
enum DialogKind {
    Open,
    OpenVault,
    SaveAs { after: Option<Pending>, tab_id: u64 },
    Export(ExportKind),
}

/// An in-flight native file dialog running on a worker thread.
///
/// On Linux/Wayland, `rfd::FileDialog` blocks waiting on xdg-desktop-portal;
/// running it on the UI thread stalls winit's event loop so it stops answering
/// compositor `xdg_wm_base.ping` heartbeats and triggers "not responding".
pub struct ActiveDialog {
    kind: DialogKind,
    rx: Receiver<Option<PathBuf>>,
}

#[derive(Clone, Copy, Debug)]
pub enum ExportKind {
    Png,
    Svg,
    Pdf,
    Opml,
    FreeMind,
    Text,
    XMind,
}

impl ExportKind {
    pub const ALL: [ExportKind; 7] = [
        ExportKind::Png,
        ExportKind::Svg,
        ExportKind::Pdf,
        ExportKind::Opml,
        ExportKind::FreeMind,
        ExportKind::Text,
        ExportKind::XMind,
    ];
    pub fn label(self) -> &'static str {
        match self {
            ExportKind::Png => "PNG image…",
            ExportKind::Svg => "SVG image…",
            ExportKind::Pdf => "PDF…",
            ExportKind::Opml => "OPML outline…",
            ExportKind::FreeMind => "FreeMind (.mm)…",
            ExportKind::Text => "Indented text…",
            ExportKind::XMind => "XMind (.xmind)…",
        }
    }
    fn filter(self) -> (&'static str, &'static str) {
        match self {
            ExportKind::Png => ("PNG image", "png"),
            ExportKind::Svg => ("SVG image", "svg"),
            ExportKind::Pdf => ("PDF document", "pdf"),
            ExportKind::Opml => ("OPML", "opml"),
            ExportKind::FreeMind => ("FreeMind map", "mm"),
            ExportKind::Text => ("Text", "txt"),
            ExportKind::XMind => ("XMind map", "xmind"),
        }
    }
}

fn with_ext(path: PathBuf, ext: &str) -> PathBuf {
    let has = path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case(ext));
    if has {
        path
    } else {
        let mut s = path.into_os_string();
        s.push(".");
        s.push(ext);
        PathBuf::from(s)
    }
}

fn stem(path: &Option<PathBuf>, import_name: &Option<String>) -> String {
    path.as_ref()
        .and_then(|p| p.file_stem())
        .map(|s| s.to_string_lossy().to_string())
        .or_else(|| import_name.clone())
        .unwrap_or_else(|| "Untitled".into())
}

fn start_dir(path: &Option<PathBuf>) -> Option<PathBuf> {
    path.as_ref().and_then(|p| p.parent()).map(Path::to_path_buf)
}

fn home_documents_dir() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)?;
    let docs = home.join("Documents");
    if docs.is_dir() {
        Some(docs)
    } else if home.is_dir() {
        Some(home)
    } else {
        None
    }
}

impl App {
    fn reset_view_state(&mut self) {
        self.editing = None;
        self.clear_transient_interactions();
        self.tab_mut().reset_view_state();
    }

    /// Replaces the current tab with a fresh blank document (e.g. MCP `new_map`).
    pub fn new_doc(&mut self) {
        let mut doc = Document::default();
        self.apply_new_map_defaults(&mut doc);
        let (default_view, auto_fit) = (self.default_view, self.auto_fit_on_open);
        let tab = self.tab_mut();
        tab.ed.load(doc);
        tab.path = None;
        tab.import_name = None;
        tab.view = default_view;
        tab.auto_fit = auto_fit;
        self.reset_view_state();
    }

    fn spawn_dialog(
        &mut self,
        ctx: &egui::Context,
        kind: DialogKind,
        run: impl FnOnce() -> Option<PathBuf> + Send + 'static,
    ) {
        if self.file_dialog.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        match std::thread::Builder::new().name("bw-file-dialog".into()).spawn(move || {
            let result = run();
            let _ = tx.send(result);
            ctx.request_repaint();
        }) {
            Ok(_) => self.file_dialog = Some(ActiveDialog { kind, rx }),
            Err(e) => self.error = Some(format!("Could not open file dialog:\n{e}")),
        }
    }

    /// Finishes an in-flight background file dialog once the user picks a file
    /// or cancels. Called once per frame.
    pub fn poll_file_dialog(&mut self, ctx: &egui::Context) {
        let result = match &self.file_dialog {
            Some(d) => match d.rx.try_recv() {
                Ok(path) => path,
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => None,
            },
            None => return,
        };
        let dialog = self.file_dialog.take().unwrap();
        let Some(p) = result else {
            if matches!(dialog.kind, DialogKind::SaveAs { after: Some(Pending::Quit), .. }) {
                self.skip_dirty_on_quit.clear();
            }
            return;
        };
        match dialog.kind {
            DialogKind::Open => self.open_file(p),
            DialogKind::OpenVault => {
                self.vault.open_vault(p);
                self.show_vault_panel = true;
                if let Some(cur) = self.tab().path.clone() {
                    self.vault.reveal_file(&cur);
                }
            }
            DialogKind::SaveAs { after, tab_id } => {
                let p = match Format::from_path(&p) {
                    Some(Format::Markdown | Format::XMind) => p,
                    _ => with_ext(p, "md"),
                };
                if let Some(idx) = self.tab_index_by_id(tab_id) {
                    if self.write_tab_to(ctx, idx, p.clone()) {
                        self.open_tabs[idx].path = Some(p);
                        if let Some(next) = after {
                            self.run_pending(ctx, next);
                        }
                    }
                }
            }
            DialogKind::Export(kind) => {
                self.end_edit(ctx, true);
                let (_, ext) = kind.filter();
                let p = with_ext(p, ext);
                let res = {
                    let tab = self.tab();
                    io::save_path_with_options(&p, &tab.ed.doc, tab.ed.active, self.save_fold_state)
                };
                match res {
                    Ok(()) => self.set_status(ctx, format!("Exported {}", p.display())),
                    Err(e) => self.error = Some(format!("Could not export {}:\n{e}", p.display())),
                }
            }
        }
    }

    pub fn open_dialog(&mut self, ctx: &egui::Context) {
        if self.file_dialog.is_some() {
            return;
        }
        let mut d = rfd::FileDialog::new()
            .add_filter("All supported", io::OPEN_EXTENSIONS)
            .add_filter("Markdown map", &["md", "markdown"])
            .add_filter("XMind map", &["xmind"])
            .add_filter("OPML", &["opml"])
            .add_filter("FreeMind / Freeplane", &["mm"])
            .add_filter("Indented text", &["txt"])
            .add_filter("Legacy Branchwork (.bwmap)", &["bwmap"]);
        if let Some(dir) = start_dir(&self.tab().path)
            .or_else(|| self.vault.root().map(Path::to_path_buf))
            .or_else(home_documents_dir)
        {
            d = d.set_directory(dir);
        }
        self.spawn_dialog(ctx, DialogKind::Open, move || d.pick_file());
    }

    pub fn open_vault_dialog(&mut self, ctx: &egui::Context) {
        if self.file_dialog.is_some() {
            return;
        }
        let mut d = rfd::FileDialog::new();
        if let Some(dir) = self.vault.root().map(Path::to_path_buf).or_else(|| start_dir(&self.tab().path)) {
            d = d.set_directory(dir);
        }
        self.spawn_dialog(ctx, DialogKind::OpenVault, move || d.pick_folder());
    }

    pub fn open_file(&mut self, path: PathBuf) {
        self.open_file_at(path, None);
    }

    /// Opens a file in browser-tab style:
    /// 1. If already open in any tab, switch to that tab (and jump to `heading`).
    /// 2. Else if the current tab is a pristine blank, load into it.
    /// 3. Else open in a new tab and make it active.
    pub fn open_file_at(&mut self, path: PathBuf, heading: Option<String>) {
        match tabs::choose_open_slot(&self.open_tabs, self.active_tab, &path) {
            OpenSlot::Existing(idx) => {
                self.editing = None;
                self.clear_transient_interactions();
                self.active_tab = idx;
                if let Some(h) = heading {
                    let _ = self.jump_to_heading(&h);
                }
                self.vault.reveal_file(&path);
                self.vault.record_visit(path);
                self.vault.invalidate_backlinks();
            }
            slot => match io::open_path_with_options(&path, self.save_fold_state) {
                Ok(mut doc) => {
                    if !self.save_fold_state {
                        doc.apply_max_visible_layers(self.default_map_layers);
                    }
                    // Save goes back to the same file for Markdown maps (Branchwork's
                    // native format) and .xmind files Branchwork wrote. Anything else
                    // (XMind's own files, OPML, FreeMind, legacy .bwmap) is treated as
                    // an import: Save asks for a new .md file, so the original is left
                    // untouched.
                    let in_place = match Format::from_path(&path) {
                        Some(Format::Markdown) => true,
                        Some(Format::XMind) => {
                            std::fs::read(&path).map(|b| io::xmind::created_by_branchwork(&b)).unwrap_or(false)
                        }
                        _ => false,
                    };
                    let import_name = path.file_stem().map(|s| s.to_string_lossy().to_string());
                    let tab_path = in_place.then_some(path.clone());

                    match slot {
                        OpenSlot::ReuseCurrent => {
                            let (default_view, auto_fit) = (self.default_view, self.auto_fit_on_open);
                            let tab = self.tab_mut();
                            tab.ed.load(doc);
                            tab.import_name = import_name;
                            tab.path = tab_path;
                            tab.view = default_view;
                            tab.auto_fit = auto_fit;
                            self.reset_view_state();
                        }
                        OpenSlot::NewTab => {
                            self.editing = None;
                            self.clear_transient_interactions();
                            let id = self.next_tab_id;
                            self.next_tab_id += 1;
                            let mut new_tab = MapTab::from_doc(id, doc, tab_path, import_name);
                            new_tab.view = self.default_view;
                            new_tab.auto_fit = self.auto_fit_on_open;
                            self.open_tabs.push(new_tab);
                            self.active_tab = self.open_tabs.len() - 1;
                        }
                        OpenSlot::Existing(_) => unreachable!(),
                    }

                    self.vault.reveal_file(&path);
                    self.vault.record_visit(path.clone());
                    self.vault.invalidate_backlinks();
                    if let Some(h) = heading {
                        let _ = self.jump_to_heading(&h);
                    }
                    if !in_place {
                        // An import is new, unsaved work.
                        let tab = self.tab_mut();
                        tab.saved_rev = tab.ed.revision.wrapping_sub(1);
                        self.status = Some((
                            format!(
                                "Imported {}. Save will ask for a new file, so the original is left untouched.",
                                path.file_name().unwrap_or_default().to_string_lossy()
                            ),
                            -1.0,
                        ));
                    }
                }
                Err(e) => self.error = Some(format!("Could not open {}:\n{e}", path.display())),
            },
        }
    }

    /// Saves in place, or asks where.
    pub fn save(&mut self, ctx: &egui::Context) {
        self.save_then(ctx, None);
    }

    /// Saves in place (or asks where), then runs `after` once the save succeeds.
    pub fn save_then(&mut self, ctx: &egui::Context, after: Option<Pending>) {
        match self.tab().path.clone() {
            Some(p) => {
                let idx = self.active_tab;
                if self.write_tab_to(ctx, idx, p) {
                    if let Some(next) = after {
                        self.run_pending(ctx, next);
                    }
                }
            }
            None => self.save_as_then(ctx, after),
        }
    }

    pub fn save_as(&mut self, ctx: &egui::Context) {
        self.save_as_then(ctx, None);
    }

    fn save_as_then(&mut self, ctx: &egui::Context, after: Option<Pending>) {
        if self.file_dialog.is_some() {
            return;
        }
        self.end_edit(ctx, true);
        let tab = self.tab();
        let tab_id = tab.id;
        let base = stem(&tab.path, &tab.import_name);
        let base = base.strip_suffix(".md").unwrap_or(&base);
        let mut d = rfd::FileDialog::new()
            .add_filter("Markdown map", &["md"])
            .add_filter("XMind map", &["xmind"])
            .set_file_name(format!("{base}.md"));
        if let Some(dir) = start_dir(&tab.path)
            .or_else(|| self.vault.root().map(Path::to_path_buf))
            .or_else(home_documents_dir)
        {
            d = d.set_directory(dir);
        }
        self.spawn_dialog(ctx, DialogKind::SaveAs { after, tab_id }, move || d.save_file());
    }

    fn write_tab_to(&mut self, ctx: &egui::Context, idx: usize, p: PathBuf) -> bool {
        if idx == self.active_tab {
            self.end_edit(ctx, true);
        }
        let res = {
            let tab = &self.open_tabs[idx];
            io::save_path_with_options(&p, &tab.ed.doc, tab.ed.active, self.save_fold_state)
        };
        match res {
            Ok(()) => {
                let tab = &mut self.open_tabs[idx];
                tab.saved_rev = tab.ed.revision;
                if self.vault.root().is_some_and(|r| p.starts_with(r)) {
                    self.vault.refresh();
                    self.vault.reveal_file(&p);
                }
                self.vault.invalidate_backlinks();
                let note = if Format::from_path(&p) == Some(Format::XMind) {
                    " (themes and line styles are kept only in .md)"
                } else {
                    ""
                };
                self.set_status(ctx, format!("Saved {}{note}", p.display()));
                true
            }
            Err(e) => {
                self.error = Some(format!("Could not save {}:\n{e}", p.display()));
                false
            }
        }
    }

    pub fn export(&mut self, ctx: &egui::Context, kind: ExportKind) {
        if self.file_dialog.is_some() {
            return;
        }
        self.end_edit(ctx, true);
        let (name, ext) = kind.filter();
        let tab = self.tab();
        let sheet = &tab.ed.sheet().title;
        let mut d = rfd::FileDialog::new()
            .add_filter(name, &[ext])
            .set_file_name(format!("{} - {sheet}.{ext}", stem(&tab.path, &tab.import_name)));
        if let Some(dir) = start_dir(&tab.path).or_else(home_documents_dir) {
            d = d.set_directory(dir);
        }
        self.spawn_dialog(ctx, DialogKind::Export(kind), move || d.save_file());
    }
}
