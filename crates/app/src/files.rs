//! New, open, save and export.

use std::path::{Path, PathBuf};

use bw_core::io::{self, Format};
use bw_core::model::Document;
use eframe::egui;

use crate::App;

#[derive(Clone, Copy, Debug)]
pub enum ExportKind {
    Png,
    Svg,
    Pdf,
    Markdown,
    Opml,
    FreeMind,
    Text,
    XMind,
}

impl ExportKind {
    pub const ALL: [ExportKind; 8] = [
        ExportKind::Png,
        ExportKind::Svg,
        ExportKind::Pdf,
        ExportKind::Markdown,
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
            ExportKind::Markdown => "Markdown outline…",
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
            ExportKind::Markdown => ("Markdown", "md"),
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

impl App {
    fn reset_view_state(&mut self) {
        self.selected = self.ed.root().id.clone();
        self.editing = None;
        self.topic_drag = None;
        self.renaming_sheet = None;
        self.fit_pending = true;
        self.saved_rev = self.ed.revision;
    }

    pub fn new_doc(&mut self) {
        self.ed.load(Document::default());
        self.path = None;
        self.import_name = None;
        self.reset_view_state();
    }

    pub fn open_dialog(&mut self) {
        let mut d = rfd::FileDialog::new()
            .add_filter("All supported", io::OPEN_EXTENSIONS)
            .add_filter("Branchwork map", &["bwmap"])
            .add_filter("XMind map", &["xmind"])
            .add_filter("Markdown", &["md", "markdown"])
            .add_filter("OPML", &["opml"])
            .add_filter("FreeMind / Freeplane", &["mm"])
            .add_filter("Indented text", &["txt"]);
        if let Some(dir) = start_dir(&self.path) {
            d = d.set_directory(dir);
        }
        if let Some(p) = d.pick_file() {
            self.open_file(p);
        }
    }

    pub fn open_file(&mut self, path: PathBuf) {
        match io::open_path(&path) {
            Ok(doc) => {
                self.ed.load(doc);
                // Save goes back to the same file only for Branchwork maps and
                // .xmind files Branchwork wrote. Anything else (XMind's own
                // files, outlines) is treated as an import: Save asks for a new
                // name, so features Branchwork doesn't keep (relationships,
                // images, icons...) are never lost from the original.
                let in_place = match Format::from_path(&path) {
                    Some(Format::Native) => true,
                    Some(Format::XMind) => {
                        std::fs::read(&path).map(|b| io::xmind::created_by_branchwork(&b)).unwrap_or(false)
                    }
                    _ => false,
                };
                self.import_name = path.file_stem().map(|s| s.to_string_lossy().to_string());
                self.path = in_place.then_some(path.clone());
                self.reset_view_state();
                if !in_place {
                    // An import is new, unsaved work.
                    self.saved_rev = self.ed.revision.wrapping_sub(1);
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
        }
    }

    /// Saves in place, or asks where. Returns true if saved.
    pub fn save(&mut self, ctx: &egui::Context) -> bool {
        match self.path.clone() {
            Some(p) => self.write_to(ctx, p),
            None => self.save_as(ctx),
        }
    }

    pub fn save_as(&mut self, ctx: &egui::Context) -> bool {
        let mut d = rfd::FileDialog::new()
            .add_filter("Branchwork map", &["bwmap"])
            .add_filter("XMind map", &["xmind"])
            .set_file_name(format!("{}.bwmap", stem(&self.path, &self.import_name)));
        if let Some(dir) = start_dir(&self.path) {
            d = d.set_directory(dir);
        }
        let Some(p) = d.save_file() else { return false };
        let p = match Format::from_path(&p) {
            Some(Format::Native | Format::XMind) => p,
            _ => with_ext(p, "bwmap"),
        };
        if self.write_to(ctx, p.clone()) {
            self.path = Some(p);
            true
        } else {
            false
        }
    }

    fn write_to(&mut self, ctx: &egui::Context, p: PathBuf) -> bool {
        self.end_edit(ctx, true);
        match io::save_path(&p, &self.ed.doc, self.ed.active) {
            Ok(()) => {
                self.saved_rev = self.ed.revision;
                let note = if Format::from_path(&p) == Some(Format::XMind) {
                    " (themes and line styles are kept only in .bwmap)"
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
        self.end_edit(ctx, true);
        let (name, ext) = kind.filter();
        let sheet = &self.ed.sheet().title;
        let mut d = rfd::FileDialog::new()
            .add_filter(name, &[ext])
            .set_file_name(format!("{} - {sheet}.{ext}", stem(&self.path, &self.import_name)));
        if let Some(dir) = start_dir(&self.path) {
            d = d.set_directory(dir);
        }
        let Some(p) = d.save_file() else { return };
        let p = with_ext(p, ext);
        match io::save_path(&p, &self.ed.doc, self.ed.active) {
            Ok(()) => self.set_status(ctx, format!("Exported {}", p.display())),
            Err(e) => self.error = Some(format!("Could not export {}:\n{e}", p.display())),
        }
    }
}
