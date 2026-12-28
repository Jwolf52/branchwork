//! Browser-style multi-tab state for open mind maps.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use bw_core::layout::Layout;
use bw_core::model::{Document, TopicId};
use bw_core::scene::Scene;
use bw_core::Editor;
use eframe::egui::Vec2;

use crate::{Area, Camera, View};

/// Maximum number of recently closed tabs kept for reopening (`Ctrl+Shift+T`).
pub const MAX_CLOSED_TABS: usize = 25;
/// Soft byte budget for in-memory closed tab snapshots (always keeping at least 3).
pub const MAX_CLOSED_TAB_BYTES: usize = 16 * 1024 * 1024;
const MIN_CLOSED_TABS: usize = 3;

/// Cache key for the active tab's laid-out [`Layout`] and [`Scene`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct RenderCacheKey {
    pub rev: u64,
    pub view_rev: u64,
    pub active_sheet: usize,
    pub theme_gen: u64,
    pub ppp_bits: u32,
}

/// Per-map state stored in each open browser-style tab.
pub struct MapTab {
    pub id: u64,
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
    pub cam: Camera,
    pub fit_pending: bool,
    pub auto_fit: bool,
    /// Editor revision the canvas last drew; a change means "show the selection".
    pub map_rev: u64,
    pub reveal_map: bool,
    pub reveal_outline: bool,
    pub view: View,
    pub area: Area,
    pub renaming_sheet: Option<(usize, String)>,
    /// Cached layout and scene for the active sheet, cleared when switching away.
    pub render_cache: Option<(RenderCacheKey, Arc<Layout>, Arc<Scene>)>,
}

impl MapTab {
    pub fn new_blank(id: u64) -> Self {
        Self::from_doc(id, Document::default(), None, None)
    }

    pub fn from_doc(
        id: u64,
        doc: Document,
        path: Option<PathBuf>,
        import_name: Option<String>,
    ) -> Self {
        let mut ed = Editor::default();
        ed.load(doc);
        let saved_rev = ed.revision;
        let selected = ed.root().id.clone();
        Self {
            id,
            ed,
            path,
            import_name,
            saved_rev,
            selected,
            multi: Vec::new(),
            cam: Camera { offset: Vec2::ZERO, zoom: 1.0 },
            fit_pending: true,
            auto_fit: true,
            map_rev: 0,
            reveal_map: false,
            reveal_outline: false,
            view: View::Map,
            area: Area::Map,
            renaming_sheet: None,
            render_cache: None,
        }
    }

    pub fn clear_render_cache(&mut self) {
        self.render_cache = None;
    }

    pub fn dirty(&self) -> bool {
        self.ed.revision != self.saved_rev
    }

    /// True for a fresh, unmodified single-sheet blank tab that can be reused
    /// in place when the user opens a file.
    pub fn is_pristine_blank(&self) -> bool {
        self.path.is_none()
            && self.import_name.is_none()
            && !self.dirty()
            && self.ed.doc.sheets.len() == 1
            && !self.ed.can_undo()
    }

    /// Short display title for the tab bar.
    pub fn tab_title(&self) -> String {
        if let Some(stem) = self.path.as_ref().and_then(|p| p.file_stem()) {
            let s = stem.to_string_lossy();
            if !s.is_empty() {
                return s.to_string();
            }
        }
        if let Some(name) = self.import_name.as_deref() {
            if !name.is_empty() {
                return name.to_string();
            }
        }
        let root_title = self.ed.root().title.trim();
        if !root_title.is_empty() && root_title != "Central Topic" {
            return root_title.to_string();
        }
        "Untitled".to_string()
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

    /// Keeps the selection pointing at a topic that exists (after undo, etc.).
    pub fn fix_selection(&mut self) {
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
    }

    pub fn reset_view_state(&mut self) {
        self.selected = self.ed.root().id.clone();
        self.multi.clear();
        self.renaming_sheet = None;
        self.fit_pending = true;
        self.saved_rev = self.ed.revision;
    }
}

/// Snapshot of a closed tab kept on the reopen stack.
/// Clean file-backed tabs drop their in-memory `Document` and reload from disk
/// on reopen to keep long-running RAM usage low.
#[derive(Clone, Debug)]
pub struct ClosedTab {
    pub path: Option<PathBuf>,
    pub import_name: Option<String>,
    pub doc: Option<Document>,
    pub active_sheet: usize,
    pub saved_rev: u64,
    pub cam: Camera,
    pub view: View,
    pub area: Area,
    pub index: usize,
    pub was_dirty: bool,
}

impl ClosedTab {
    pub fn approx_bytes(&self) -> usize {
        self.doc.as_ref().map_or(0, Document::approx_bytes)
    }

    pub fn from_tab(tab: &MapTab, index: usize) -> Self {
        let keep_in_memory = tab.dirty() || tab.path.is_none();
        Self {
            path: tab.path.clone(),
            import_name: tab.import_name.clone(),
            doc: keep_in_memory.then(|| tab.ed.doc.clone()),
            active_sheet: tab.ed.active,
            saved_rev: tab.saved_rev,
            cam: tab.cam,
            view: tab.view,
            area: tab.area,
            index,
            was_dirty: tab.dirty(),
        }
    }

    pub fn into_map_tab(self, id: u64, preserve_fold_state: bool) -> Option<MapTab> {
        let doc = match self.doc {
            Some(d) => d,
            None => bw_core::io::open_path_with_options(self.path.as_deref()?, preserve_fold_state).ok()?,
        };
        let mut tab = MapTab::from_doc(id, doc, self.path, self.import_name);
        if self.active_sheet < tab.ed.doc.sheets.len() {
            tab.ed.select_sheet(self.active_sheet);
            tab.selected = tab.ed.root().id.clone();
        }
        tab.saved_rev = if self.was_dirty {
            tab.ed.revision.wrapping_sub(1)
        } else {
            tab.ed.revision
        };
        tab.cam = self.cam;
        tab.view = self.view;
        tab.area = self.area;
        tab.fit_pending = false;
        tab.auto_fit = false;
        Some(tab)
    }
}

/// Finds the index of an open tab displaying `path`.
/// Uses canonical paths when available so symlinks and relative segments match.
pub fn find_by_path(tabs: &[MapTab], path: &Path) -> Option<usize> {
    let target_canon = std::fs::canonicalize(path).ok();
    tabs.iter().position(|t| {
        let Some(p) = t.path.as_deref() else { return false };
        if p == path {
            return true;
        }
        match (&target_canon, std::fs::canonicalize(p).ok()) {
            (Some(a), Some(b)) => a == &b,
            _ => false,
        }
    })
}

/// Allocates a new blank tab, appends it, and activates it. Returns its index.
pub fn open_new_tab(tabs: &mut Vec<MapTab>, active: &mut usize, next_id: &mut u64) -> usize {
    let id = *next_id;
    *next_id += 1;
    tabs.push(MapTab::new_blank(id));
    *active = tabs.len() - 1;
    *active
}

/// Closes the tab at `idx`, pushing it onto `closed` (capped at [`MAX_CLOSED_TABS`]).
/// If it was the last tab, replaces it with a fresh blank tab.
pub fn close_tab(
    tabs: &mut Vec<MapTab>,
    active: &mut usize,
    closed: &mut Vec<ClosedTab>,
    next_id: &mut u64,
    idx: usize,
) -> bool {
    if idx >= tabs.len() {
        return false;
    }
    let removed = tabs.remove(idx);
    // Don't clutter reopen history with untouched blank tabs.
    if !removed.is_pristine_blank() {
        closed.push(ClosedTab::from_tab(&removed, idx));
        let mut drained = false;
        if closed.len() > MAX_CLOSED_TABS {
            let overflow = closed.len() - MAX_CLOSED_TABS;
            closed.drain(0..overflow);
            drained = true;
        }
        let mut total_bytes: usize = closed.iter().map(ClosedTab::approx_bytes).sum();
        while closed.len() > MIN_CLOSED_TABS && total_bytes > MAX_CLOSED_TAB_BYTES {
            let evicted = closed.remove(0);
            total_bytes = total_bytes.saturating_sub(evicted.approx_bytes());
            drained = true;
        }
        if drained && closed.capacity() > closed.len().saturating_mul(4).max(32) {
            closed.shrink_to_fit();
        }
    }
    if tabs.is_empty() {
        let id = *next_id;
        *next_id += 1;
        tabs.push(MapTab::new_blank(id));
        *active = 0;
    } else if *active >= tabs.len() {
        *active = tabs.len() - 1;
    } else if idx < *active {
        *active -= 1;
    }
    true
}

/// Pops the most recently closed tab and restores it at its clamped index.
/// If the sole open tab is a pristine blank, replaces it so reopening doesn't
/// leave a stray blank tab behind.
pub fn reopen_closed_tab(
    tabs: &mut Vec<MapTab>,
    active: &mut usize,
    closed: &mut Vec<ClosedTab>,
    next_id: &mut u64,
    preserve_fold_state: bool,
) -> Option<usize> {
    while let Some(snap) = closed.pop() {
        let target_idx = snap.index;
        let id = *next_id;
        let Some(restored) = snap.into_map_tab(id, preserve_fold_state) else {
            continue;
        };
        *next_id += 1;
        if tabs.len() == 1 && tabs[0].is_pristine_blank() {
            tabs[0] = restored;
            *active = 0;
            return Some(0);
        }
        let pos = target_idx.min(tabs.len());
        tabs.insert(pos, restored);
        *active = pos;
        return Some(pos);
    }
    None
}

/// Decides which tab slot should receive a newly opened file:
/// - `Existing(i)` if `path` is already open in tab `i`.
/// - `ReuseCurrent` if the active tab is a pristine blank.
/// - `NewTab` otherwise.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum OpenSlot {
    Existing(usize),
    ReuseCurrent,
    NewTab,
}

pub fn choose_open_slot(tabs: &[MapTab], active: usize, path: &Path) -> OpenSlot {
    if let Some(i) = find_by_path(tabs, path) {
        return OpenSlot::Existing(i);
    }
    if tabs.get(active).is_some_and(MapTab::is_pristine_blank) {
        OpenSlot::ReuseCurrent
    } else {
        OpenSlot::NewTab
    }
}

pub fn any_dirty(tabs: &[MapTab]) -> bool {
    tabs.iter().any(MapTab::dirty)
}

pub fn first_dirty(tabs: &[MapTab]) -> Option<usize> {
    tabs.iter().position(MapTab::dirty)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_state() -> (Vec<MapTab>, usize, Vec<ClosedTab>, u64) {
        let tabs = vec![MapTab::new_blank(1)];
        (tabs, 0, Vec::new(), 2)
    }

    #[test]
    fn new_tab_and_switch() {
        let (mut tabs, mut active, _closed, mut next_id) = test_state();
        assert_eq!(tabs.len(), 1);
        assert_eq!(active, 0);

        let i1 = open_new_tab(&mut tabs, &mut active, &mut next_id);
        assert_eq!(i1, 1);
        assert_eq!(active, 1);
        assert_eq!(tabs.len(), 2);
        assert_ne!(tabs[0].id, tabs[1].id);

        active = 0;
        let root_id = tabs[active].ed.root().id.clone();
        tabs[active].ed.set_title(&root_id, "Alpha");
        assert_eq!(tabs[0].tab_title(), "Alpha");
        assert_eq!(tabs[1].tab_title(), "Untitled");
    }

    #[test]
    fn close_tab_and_reopen_closed() {
        let (mut tabs, mut active, mut closed, mut next_id) = test_state();
        let root0 = tabs[0].ed.root().id.clone();
        tabs[0].ed.set_title(&root0, "First");
        tabs[0].saved_rev = tabs[0].ed.revision;

        open_new_tab(&mut tabs, &mut active, &mut next_id);
        let root1 = tabs[1].ed.root().id.clone();
        tabs[1].ed.set_title(&root1, "Second");
        tabs[1].cam.zoom = 1.75;
        tabs[1].view = View::Outline;
        // Leave second tab dirty.
        assert!(tabs[1].dirty());

        close_tab(&mut tabs, &mut active, &mut closed, &mut next_id, 1);
        assert_eq!(tabs.len(), 1);
        assert_eq!(active, 0);
        assert_eq!(closed.len(), 1);

        let reopened = reopen_closed_tab(&mut tabs, &mut active, &mut closed, &mut next_id, false);
        assert_eq!(reopened, Some(1));
        assert_eq!(active, 1);
        assert_eq!(tabs[1].tab_title(), "Second");
        assert!(tabs[1].dirty());
        assert_eq!(tabs[1].cam.zoom, 1.75);
        assert_eq!(tabs[1].view, View::Outline);
        assert!(!tabs[1].fit_pending);
    }

    #[test]
    fn duplicate_file_focuses_existing() {
        let (mut tabs, mut active, _closed, mut next_id) = test_state();
        tabs[0].path = Some(PathBuf::from("/tmp/branchwork-test-a.md"));
        open_new_tab(&mut tabs, &mut active, &mut next_id);
        tabs[1].path = Some(PathBuf::from("/tmp/branchwork-test-b.md"));

        assert_eq!(
            choose_open_slot(&tabs, active, Path::new("/tmp/branchwork-test-a.md")),
            OpenSlot::Existing(0)
        );
        assert_eq!(
            choose_open_slot(&tabs, active, Path::new("/tmp/branchwork-test-c.md")),
            OpenSlot::NewTab
        );
    }

    #[test]
    fn pristine_blank_reuse() {
        let (mut tabs, active, _closed, _next_id) = test_state();
        assert!(tabs[0].is_pristine_blank());
        assert_eq!(
            choose_open_slot(&tabs, active, Path::new("/tmp/some-map.md")),
            OpenSlot::ReuseCurrent
        );

        let root_id = tabs[0].ed.root().id.clone();
        tabs[0].ed.set_title(&root_id, "Edited");
        assert!(!tabs[0].is_pristine_blank());
        assert_eq!(
            choose_open_slot(&tabs, active, Path::new("/tmp/some-map.md")),
            OpenSlot::NewTab
        );
    }

    #[test]
    fn multi_tab_dirty_detection() {
        let (mut tabs, mut active, _closed, mut next_id) = test_state();
        open_new_tab(&mut tabs, &mut active, &mut next_id);
        open_new_tab(&mut tabs, &mut active, &mut next_id);
        assert!(!any_dirty(&tabs));
        assert_eq!(first_dirty(&tabs), None);

        let r1 = tabs[1].ed.root().id.clone();
        tabs[1].ed.set_title(&r1, "Modified 1");
        let r2 = tabs[2].ed.root().id.clone();
        tabs[2].ed.set_title(&r2, "Modified 2");
        assert!(any_dirty(&tabs));
        assert_eq!(first_dirty(&tabs), Some(1));

        tabs[1].saved_rev = tabs[1].ed.revision;
        assert!(any_dirty(&tabs));
        assert_eq!(first_dirty(&tabs), Some(2));

        tabs[2].saved_rev = tabs[2].ed.revision;
        assert!(!any_dirty(&tabs));
        assert_eq!(first_dirty(&tabs), None);
    }

    #[test]
    fn closed_tabs_cap() {
        let (mut tabs, mut active, mut closed, mut next_id) = test_state();
        for i in 0..(MAX_CLOSED_TABS + 10) {
            let root = tabs[active].ed.root().id.clone();
            tabs[active].ed.set_title(&root, &format!("Map {i}"));
            let idx = active;
            close_tab(&mut tabs, &mut active, &mut closed, &mut next_id, idx);
        }
        assert_eq!(closed.len(), MAX_CLOSED_TABS);
        let newest = closed.last().unwrap().doc.as_ref().unwrap().sheets[0].root.title.clone();
        assert_eq!(newest, format!("Map {}", MAX_CLOSED_TABS + 9));
        let oldest = closed.first().unwrap().doc.as_ref().unwrap().sheets[0].root.title.clone();
        assert_eq!(oldest, "Map 10");
    }

    #[test]
    fn clean_file_closed_tab_drops_doc_and_reloads_from_disk() {
        let path = std::env::temp_dir().join(format!("bw-tab-reopen-{}.md", std::process::id()));
        std::fs::write(&path, "# Saved Map\n\n## Child\n").unwrap();
        let doc = bw_core::io::open_path(&path).unwrap();

        let mut tabs = vec![MapTab::from_doc(1, doc, Some(path.clone()), None)];
        let mut active = 0;
        let mut closed = Vec::new();
        let mut next_id = 2;
        assert!(!tabs[0].dirty());

        close_tab(&mut tabs, &mut active, &mut closed, &mut next_id, 0);
        assert_eq!(closed.len(), 1);
        assert!(closed[0].doc.is_none(), "clean file-backed tab must not keep Document in RAM");

        let reopened = reopen_closed_tab(&mut tabs, &mut active, &mut closed, &mut next_id, false);
        assert_eq!(reopened, Some(0));
        assert_eq!(tabs[0].ed.root().title, "Saved Map");
        assert_eq!(tabs[0].ed.root().children.len(), 1);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn closed_tabs_byte_budget_evicts_heavy_snapshots() {
        let (mut tabs, mut active, mut closed, mut next_id) = test_state();
        let big_note = "a".repeat(3_500_000);
        for i in 0..8 {
            let root = tabs[active].ed.root().id.clone();
            tabs[active].ed.set_title(&root, &format!("Heavy {i}"));
            tabs[active].ed.set_notes(&root, &big_note);
            let idx = active;
            close_tab(&mut tabs, &mut active, &mut closed, &mut next_id, idx);
        }
        assert!(closed.len() >= MIN_CLOSED_TABS);
        assert!(closed.len() <= 5, "expected byte budget eviction, got {}", closed.len());
    }
}
