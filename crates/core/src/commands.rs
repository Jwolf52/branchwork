//! The editor: owns the document, applies edits and keeps undo/redo history.
//!
//! Every edit snapshots the document first. Maps are small, so a full
//! snapshot is cheap and makes undo impossible to get subtly wrong.
//! Continuous edits (typing a title, dragging a colour slider) pass a
//! coalescing tag so that one gesture becomes one undo step.

use std::collections::VecDeque;

use crate::model::{Document, EdgeStyle, LayoutKind, Sheet, Topic, TopicId, TopicStyle};

const MAX_UNDO: usize = 200;
const MAX_REDO: usize = 200;
const MIN_UNDO_STEPS: usize = 10;
const MAX_HISTORY_BYTES: usize = 16 * 1024 * 1024;

#[derive(Clone, Debug)]
pub struct Editor {
    pub doc: Document,
    pub active: usize,
    undo: VecDeque<(Document, usize)>,
    redo: VecDeque<(Document, usize)>,
    last_tag: Option<String>,
    /// Increases on every document edit; compare with a saved value to know if dirty.
    pub revision: u64,
    /// Increases on view-only tree changes (such as collapsing branches when
    /// fold state is not saved) so layout/render caches rebuild without
    /// marking the document dirty.
    pub view_revision: u64,
}

impl Default for Editor {
    fn default() -> Self {
        Self::new(Document::default())
    }
}

impl Editor {
    pub fn new(doc: Document) -> Self {
        Self {
            doc,
            active: 0,
            undo: VecDeque::new(),
            redo: VecDeque::new(),
            last_tag: None,
            revision: 0,
            view_revision: 0,
        }
    }

    /// Combined monotonic counter for render/layout caches.
    pub fn render_revision(&self) -> (u64, u64) {
        (self.revision, self.view_revision)
    }

    pub fn sheet(&self) -> &Sheet {
        &self.doc.sheets[self.active]
    }

    pub fn sheet_mut(&mut self) -> &mut Sheet {
        &mut self.doc.sheets[self.active]
    }

    pub fn root(&self) -> &Topic {
        &self.sheet().root
    }

    pub fn topic(&self, id: &str) -> Option<&Topic> {
        self.root().find(id)
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    fn trim_history(&mut self) {
        let mut total_bytes: usize = self
            .undo
            .iter()
            .chain(self.redo.iter())
            .map(|(d, _)| d.approx_bytes())
            .sum();

        while self.undo.len() > MAX_UNDO
            || (self.undo.len() > MIN_UNDO_STEPS && total_bytes > MAX_HISTORY_BYTES)
        {
            if let Some((evicted, _)) = self.undo.pop_front() {
                total_bytes = total_bytes.saturating_sub(evicted.approx_bytes());
            } else {
                break;
            }
        }

        while self.redo.len() > MAX_REDO || (!self.redo.is_empty() && total_bytes > MAX_HISTORY_BYTES) {
            if let Some((evicted, _)) = self.redo.pop_front() {
                total_bytes = total_bytes.saturating_sub(evicted.approx_bytes());
            } else {
                break;
            }
        }

        if self.undo.capacity() > self.undo.len().saturating_mul(4).max(32) {
            self.undo.shrink_to_fit();
        }
        if self.redo.capacity() > self.redo.len().saturating_mul(4).max(32) {
            self.redo.shrink_to_fit();
        }
    }

    /// Snapshot before an edit. With a tag, repeated edits with the same tag
    /// share one snapshot.
    fn checkpoint(&mut self, tag: Option<&str>) {
        self.revision += 1;
        if let (Some(t), Some(last)) = (tag, &self.last_tag) {
            if t == last {
                return;
            }
        }
        self.last_tag = tag.map(str::to_string);
        self.undo.push_back((self.doc.clone(), self.active));
        self.redo.clear();
        if self.redo.capacity() > 32 {
            self.redo.shrink_to_fit();
        }
        self.trim_history();
    }

    /// End any coalescing gesture so the next edit gets its own undo step.
    pub fn break_coalescing(&mut self) {
        self.last_tag = None;
    }

    pub fn undo(&mut self) -> bool {
        let Some((doc, active)) = self.undo.pop_back() else { return false };
        self.redo.push_back((std::mem::replace(&mut self.doc, doc), self.active));
        self.active = active.min(self.doc.sheets.len() - 1);
        self.last_tag = None;
        self.revision += 1;
        self.trim_history();
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some((doc, active)) = self.redo.pop_back() else { return false };
        self.undo.push_back((std::mem::replace(&mut self.doc, doc), self.active));
        self.active = active.min(self.doc.sheets.len() - 1);
        self.last_tag = None;
        self.revision += 1;
        self.trim_history();
        true
    }

    /// Applies a batch of changes as one undo step. `f` gets the document and
    /// the active sheet index. If it fails, the document is left exactly as
    /// it was; if it changes nothing, no undo step is recorded.
    pub fn transaction<T>(
        &mut self,
        f: impl FnOnce(&mut Document, &mut usize) -> Result<T, String>,
    ) -> Result<T, String> {
        let before = (self.doc.clone(), self.active);
        let mut active = self.active;
        match f(&mut self.doc, &mut active) {
            Err(e) => {
                self.doc = before.0;
                Err(e)
            }
            Ok(v) => {
                self.active = active.min(self.doc.sheets.len().saturating_sub(1));
                if self.doc != before.0 {
                    self.revision += 1;
                    self.last_tag = None;
                    self.undo.push_back(before);
                    self.redo.clear();
                    if self.redo.capacity() > 32 {
                        self.redo.shrink_to_fit();
                    }
                    self.trim_history();
                } else if self.active != before.1 {
                    self.last_tag = None;
                }
                Ok(v)
            }
        }
    }

    /// Replace the whole document (open/new). Clears history.
    pub fn load(&mut self, doc: Document) {
        *self = Self {
            revision: self.revision + 1,
            view_revision: self.view_revision + 1,
            ..Self::new(doc)
        };
    }

    fn topic_mut(&mut self, id: &str) -> Option<&mut Topic> {
        self.sheet_mut().root.find_mut(id)
    }

    // ---- structure -------------------------------------------------------

    pub fn add_child(&mut self, parent: &str, title: &str) -> Option<TopicId> {
        self.topic(parent)?;
        self.checkpoint(None);
        let t = Topic::new(title);
        let id = t.id.clone();
        let p = self.topic_mut(parent)?;
        p.collapsed = false;
        p.children.push(t);
        Some(id)
    }

    /// Adds after `id`. On the root this adds a child instead.
    pub fn add_sibling(&mut self, id: &str, title: &str) -> Option<TopicId> {
        let Some((parent, idx)) = self.root().parent_of(id) else {
            return self.add_child(id, title);
        };
        self.checkpoint(None);
        let t = Topic::new(title);
        let new_id = t.id.clone();
        self.topic_mut(&parent)?.children.insert(idx + 1, t);
        Some(new_id)
    }

    /// Inserts a new parent between `id` and its parent.
    pub fn add_parent(&mut self, id: &str, title: &str) -> Option<TopicId> {
        let (parent, idx) = self.root().parent_of(id)?;
        self.checkpoint(None);
        let p = self.topic_mut(&parent)?;
        let child = p.children.remove(idx);
        let mut t = Topic::new(title);
        let new_id = t.id.clone();
        t.children.push(child);
        p.children.insert(idx, t);
        Some(new_id)
    }

    /// Deletes the topic and its subtree. Returns the id that should be
    /// selected next. The root cannot be deleted.
    pub fn delete(&mut self, id: &str) -> Option<TopicId> {
        let (parent, idx) = self.root().parent_of(id)?;
        self.checkpoint(None);
        let p = self.topic_mut(&parent)?;
        p.children.remove(idx);
        let next = if p.children.is_empty() {
            p.id.clone()
        } else {
            p.children[idx.min(p.children.len() - 1)].id.clone()
        };
        Some(next)
    }

    /// Moves `id` to be child number `index` of `new_parent`.
    /// Refuses moves into its own subtree, moves of the root, or no-op moves
    /// that leave the topic at the exact same position.
    pub fn move_topic(&mut self, id: &str, new_parent: &str, index: usize) -> bool {
        let Some((old_parent, old_idx)) = self.root().parent_of(id) else { return false };
        match self.topic(id) {
            Some(t) if !t.contains(new_parent) => {}
            _ => return false,
        }
        let Some(np_len) = self.topic(new_parent).map(|t| t.children.len()) else { return false };
        let mut target_idx = index.min(np_len);
        if old_parent == new_parent {
            if target_idx > old_idx {
                target_idx -= 1;
            }
            if target_idx == old_idx {
                return false;
            }
        }
        self.checkpoint(None);
        let node = self.topic_mut(&old_parent).unwrap().children.remove(old_idx);
        let np = self.topic_mut(new_parent).unwrap();
        np.collapsed = false;
        np.children.insert(target_idx, node);
        true
    }

    /// Makes the topic a child of its previous sibling.
    pub fn indent(&mut self, id: &str) -> bool {
        let Some((parent, idx)) = self.root().parent_of(id) else { return false };
        if idx == 0 {
            return false;
        }
        let prev = self.topic(&parent).unwrap().children[idx - 1].id.clone();
        let n = self.topic(&prev).unwrap().children.len();
        self.move_topic(id, &prev, n)
    }

    /// Makes the topic a sibling of its parent, placed right after it.
    pub fn outdent(&mut self, id: &str) -> bool {
        let Some((parent, _)) = self.root().parent_of(id) else { return false };
        let Some((grand, pidx)) = self.root().parent_of(&parent) else { return false };
        self.move_topic(id, &grand, pidx + 1)
    }

    /// Moves the topic up (`delta` = -1) or down (+1) among its siblings.
    pub fn shift(&mut self, id: &str, delta: i32) -> bool {
        let Some((parent, idx)) = self.root().parent_of(id) else { return false };
        let n = self.topic(&parent).unwrap().children.len() as i32;
        let target = idx as i32 + delta;
        if target < 0 || target >= n {
            return false;
        }
        self.checkpoint(None);
        self.topic_mut(&parent).unwrap().children.swap(idx, target as usize);
        true
    }

    fn record_fold_change(&mut self, record_edit: bool) {
        if record_edit {
            self.checkpoint(None);
        } else {
            self.view_revision += 1;
        }
    }

    pub fn set_collapsed(&mut self, id: &str, collapsed: bool) -> bool {
        self.set_collapsed_with_history(id, collapsed, false)
    }

    /// Collapses or expands `id`. When `record_edit` is `false` (default),
    /// folding is treated as transient view state (no undo step, does not mark
    /// the document dirty) while bumping `view_revision` for render caches.
    pub fn set_collapsed_with_history(&mut self, id: &str, collapsed: bool, record_edit: bool) -> bool {
        match self.topic(id) {
            Some(t) if !t.children.is_empty() && t.collapsed != collapsed => {}
            _ => return false,
        }
        self.record_fold_change(record_edit);
        self.topic_mut(id).unwrap().collapsed = collapsed;
        true
    }

    pub fn toggle_collapsed(&mut self, id: &str) -> bool {
        self.toggle_collapsed_with_history(id, false)
    }

    pub fn toggle_collapsed_with_history(&mut self, id: &str, record_edit: bool) -> bool {
        let Some(c) = self.topic(id).map(|t| t.collapsed) else { return false };
        self.set_collapsed_with_history(id, !c, record_edit)
    }

    pub fn expand_all(&mut self) -> bool {
        self.expand_all_with_history(false)
    }

    pub fn expand_all_with_history(&mut self, record_edit: bool) -> bool {
        if !self.sheet().root.any_collapsed() {
            return false;
        }
        self.record_fold_change(record_edit);
        self.sheet_mut().root.expand_all();
        true
    }

    /// True if at least one visible topic is collapsed and can be expanded.
    pub fn can_expand_layer(&self) -> bool {
        fn has_visible_collapsed(t: &Topic) -> bool {
            if t.children.is_empty() {
                return false;
            }
            if t.collapsed {
                return true;
            }
            t.children.iter().any(has_visible_collapsed)
        }
        has_visible_collapsed(self.root())
    }

    /// True if at least one visible topic has expanded children that can be collapsed.
    pub fn can_collapse_layer(&self) -> bool {
        !self.root().children.is_empty() && !self.root().collapsed
    }

    pub fn expand_layer(&mut self) -> bool {
        self.expand_layer_with_history(false)
    }

    /// Expands the shallowest currently-visible collapsed layer across the sheet.
    pub fn expand_layer_with_history(&mut self, record_edit: bool) -> bool {
        fn find_min_collapsed(t: &Topic, depth: usize, best: &mut Option<usize>) {
            if t.children.is_empty() {
                return;
            }
            if t.collapsed {
                *best = Some(best.map_or(depth, |b| b.min(depth)));
                return;
            }
            for c in &t.children {
                find_min_collapsed(c, depth + 1, best);
            }
        }
        fn expand_at_depth(t: &mut Topic, depth: usize, target: usize) {
            if t.children.is_empty() {
                return;
            }
            if depth == target {
                t.collapsed = false;
                return;
            }
            if !t.collapsed {
                for c in &mut t.children {
                    expand_at_depth(c, depth + 1, target);
                }
            }
        }
        let mut target = None;
        find_min_collapsed(self.root(), 0, &mut target);
        let Some(target) = target else { return false };
        self.record_fold_change(record_edit);
        expand_at_depth(&mut self.sheet_mut().root, 0, target);
        true
    }

    pub fn collapse_layer(&mut self) -> bool {
        self.collapse_layer_with_history(false)
    }

    /// Collapses the deepest currently-visible expanded layer across the sheet.
    pub fn collapse_layer_with_history(&mut self, record_edit: bool) -> bool {
        fn find_max_expanded(t: &Topic, depth: usize, best: &mut Option<usize>) {
            if t.children.is_empty() || t.collapsed {
                return;
            }
            *best = Some(best.map_or(depth, |b| b.max(depth)));
            for c in &t.children {
                find_max_expanded(c, depth + 1, best);
            }
        }
        fn collapse_at_depth(t: &mut Topic, depth: usize, target: usize) {
            if t.children.is_empty() || t.collapsed {
                return;
            }
            if depth == target {
                t.collapsed = true;
                return;
            }
            for c in &mut t.children {
                collapse_at_depth(c, depth + 1, target);
            }
        }
        let mut target = None;
        find_max_expanded(self.root(), 0, &mut target);
        let Some(target) = target else { return false };
        self.record_fold_change(record_edit);
        collapse_at_depth(&mut self.sheet_mut().root, 0, target);
        true
    }

    /// Pastes a copy of `subtree` as the last child of `parent`.
    pub fn paste(&mut self, parent: &str, subtree: &Topic) -> Option<TopicId> {
        self.topic(parent)?;
        self.checkpoint(None);
        let mut t = subtree.clone();
        t.reassign_ids();
        let id = t.id.clone();
        let p = self.topic_mut(parent)?;
        p.collapsed = false;
        p.children.push(t);
        Some(id)
    }

    /// Replaces the central topic's title, notes and subtopics with a copy of
    /// `tree` (one undo step). The central topic keeps its id and style.
    pub fn replace_root(&mut self, tree: &Topic) -> TopicId {
        self.checkpoint(None);
        let mut t = tree.clone();
        t.reassign_ids();
        let root = &mut self.sheet_mut().root;
        root.title = t.title;
        root.notes = t.notes;
        root.children = t.children;
        root.collapsed = false;
        root.id.clone()
    }

    // ---- content ---------------------------------------------------------

    pub fn set_title(&mut self, id: &str, title: &str) -> bool {
        match self.topic(id) {
            Some(t) if t.title != title => {}
            _ => return false,
        }
        self.checkpoint(Some(&format!("title:{id}")));
        self.topic_mut(id).unwrap().title = title.to_string();
        true
    }

    pub fn set_notes(&mut self, id: &str, notes: &str) -> bool {
        let new = (!notes.trim().is_empty()).then(|| notes.to_string());
        match self.topic(id) {
            Some(t) if t.notes != new => {}
            _ => return false,
        }
        self.checkpoint(Some(&format!("notes:{id}")));
        self.topic_mut(id).unwrap().notes = new;
        true
    }

    pub fn set_link(&mut self, id: &str, link: &str) -> bool {
        let new = (!link.trim().is_empty()).then(|| link.trim().to_string());
        match self.topic(id) {
            Some(t) if t.link != new => {}
            _ => return false,
        }
        self.checkpoint(Some(&format!("link:{id}")));
        self.topic_mut(id).unwrap().link = new;
        true
    }

    pub fn set_labels(&mut self, id: &str, labels: Vec<String>) -> bool {
        let labels: Vec<String> =
            labels.into_iter().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect();
        match self.topic(id) {
            Some(t) if t.labels != labels => {}
            _ => return false,
        }
        self.checkpoint(Some(&format!("labels:{id}")));
        self.topic_mut(id).unwrap().labels = labels;
        true
    }

    /// Changes a topic's style. `tag` groups slider/colour drags into one undo step.
    pub fn set_style(&mut self, id: &str, tag: &str, f: impl FnOnce(&mut TopicStyle)) -> bool {
        let Some(t) = self.topic(id) else { return false };
        let mut style = t.style.clone();
        f(&mut style);
        if style == t.style {
            return false;
        }
        self.checkpoint(Some(&format!("style:{tag}:{id}")));
        self.topic_mut(id).unwrap().style = style;
        true
    }

    // ---- several topics at once -------------------------------------------

    /// The topics among `ids` that are not the root and not inside another
    /// topic of the list, in the order given, without duplicates.
    pub fn top_level(&self, ids: &[TopicId]) -> Vec<TopicId> {
        let root = self.root();
        let mut out: Vec<TopicId> = Vec::new();
        for id in ids {
            if *id == root.id || out.contains(id) || root.find(id).is_none() {
                continue;
            }
            let inside_other = ids
                .iter()
                .any(|o| o != id && *o != root.id && root.find(o).is_some_and(|t| t.contains(id)));
            if !inside_other {
                out.push(id.clone());
            }
        }
        out
    }

    /// Changes the style of several topics as one undo step.
    pub fn set_style_many(&mut self, ids: &[TopicId], tag: &str, f: impl Fn(&mut TopicStyle)) -> bool {
        let changes: Vec<(TopicId, TopicStyle)> = ids
            .iter()
            .filter_map(|id| {
                let t = self.topic(id)?;
                let mut s = t.style.clone();
                f(&mut s);
                (s != t.style).then(|| (id.clone(), s))
            })
            .collect();
        if changes.is_empty() {
            return false;
        }
        self.checkpoint(Some(&format!("style:{tag}:{}", ids.join(","))));
        for (id, s) in changes {
            self.topic_mut(&id).unwrap().style = s;
        }
        true
    }

    /// Deletes several topics (and their subtrees) as one undo step.
    /// Returns the id to select next.
    pub fn delete_many(&mut self, ids: &[TopicId]) -> Option<TopicId> {
        let tops = self.top_level(ids);
        match tops.len() {
            0 => return None,
            1 => return self.delete(&tops[0]),
            _ => {}
        }
        let (next, _) = self.root().parent_of(&tops[0])?;
        self.checkpoint(None);
        for id in &tops {
            if let Some((p, idx)) = self.root().parent_of(id) {
                self.topic_mut(&p).unwrap().children.remove(idx);
            }
        }
        Some(next)
    }

    /// Moves several topics to the end of `new_parent`'s children as one
    /// undo step. Topics that contain `new_parent` stay where they are.
    pub fn move_many(&mut self, ids: &[TopicId], new_parent: &str) -> usize {
        self.move_many_at(ids, new_parent, usize::MAX)
    }

    /// Moves several topics into `new_parent`'s children at `index` (measured
    /// before removal) as one undo step. Topics that contain `new_parent` stay
    /// where they are. Returns `0` without recording an undo step if nothing
    /// changes order.
    pub fn move_many_at(&mut self, ids: &[TopicId], new_parent: &str, index: usize) -> usize {
        let movable: Vec<TopicId> = self
            .top_level(ids)
            .into_iter()
            .filter(|id| self.topic(id).is_some_and(|t| !t.contains(new_parent)))
            .collect();
        if movable.is_empty() {
            return 0;
        }
        let Some(parent_children) = self.topic(new_parent).map(|t| t.children.iter().map(|c| c.id.clone()).collect::<Vec<_>>()) else {
            return 0;
        };
        let insert_at = index.min(parent_children.len());

        // Check whether removing & re-inserting leaves the exact same order.
        let mut all_in_parent = true;
        let mut adjusted = insert_at;
        for id in &movable {
            match self.root().parent_of(id) {
                Some((p, idx)) if p == new_parent => {
                    if idx < insert_at {
                        adjusted = adjusted.saturating_sub(1);
                    }
                }
                _ => all_in_parent = false,
            }
        }
        if all_in_parent {
            let mut simulated: Vec<&str> = parent_children
                .iter()
                .map(String::as_str)
                .filter(|cid| !movable.iter().any(|m| m == cid))
                .collect();
            let pos = adjusted.min(simulated.len());
            for (offset, id) in movable.iter().enumerate() {
                simulated.insert(pos + offset, id.as_str());
            }
            if simulated.len() == parent_children.len()
                && simulated.iter().zip(&parent_children).all(|(a, b)| *a == b.as_str())
            {
                return 0;
            }
        }

        self.checkpoint(None);
        let mut nodes = Vec::new();
        for id in &movable {
            if let Some((p, idx)) = self.root().parent_of(id) {
                nodes.push(self.topic_mut(&p).unwrap().children.remove(idx));
            }
        }
        let np = self.topic_mut(new_parent).unwrap();
        np.collapsed = false;
        let n = nodes.len();
        let pos = adjusted.min(np.children.len());
        np.children.splice(pos..pos, nodes);
        n
    }

    /// Collapses or expands several topics (transient view state by default).
    pub fn set_collapsed_many(&mut self, ids: &[TopicId], collapsed: bool) -> bool {
        self.set_collapsed_many_with_history(ids, collapsed, false)
    }

    /// Collapses or expands several topics, optionally recording an undo step
    /// and bumping `revision` when fold state is being persisted.
    pub fn set_collapsed_many_with_history(
        &mut self,
        ids: &[TopicId],
        collapsed: bool,
        record_edit: bool,
    ) -> bool {
        let todo: Vec<TopicId> = ids
            .iter()
            .filter(|id| self.topic(id).is_some_and(|t| !t.children.is_empty() && t.collapsed != collapsed))
            .cloned()
            .collect();
        if todo.is_empty() {
            return false;
        }
        self.record_fold_change(record_edit);
        for id in todo {
            self.topic_mut(&id).unwrap().collapsed = collapsed;
        }
        true
    }

    // ---- sheets ----------------------------------------------------------

    pub fn set_layout(&mut self, layout: LayoutKind) {
        if self.sheet().layout != layout {
            self.checkpoint(None);
            self.sheet_mut().layout = layout;
        }
    }

    pub fn set_theme(&mut self, theme: &str) {
        if self.sheet().theme != theme {
            self.checkpoint(None);
            self.sheet_mut().theme = theme.to_string();
        }
    }

    pub fn set_edge_style(&mut self, style: EdgeStyle) {
        if self.sheet().edge_style != style {
            self.checkpoint(None);
            self.sheet_mut().edge_style = style;
        }
    }

    pub fn add_sheet(&mut self) {
        self.checkpoint(None);
        let n = self.doc.sheets.len() + 1;
        self.doc.sheets.push(Sheet::blank(n));
        self.active = self.doc.sheets.len() - 1;
    }

    pub fn delete_sheet(&mut self, idx: usize) -> bool {
        if self.doc.sheets.len() <= 1 || idx >= self.doc.sheets.len() {
            return false;
        }
        self.checkpoint(None);
        self.doc.sheets.remove(idx);
        self.active = self.active.min(self.doc.sheets.len() - 1);
        true
    }

    pub fn rename_sheet(&mut self, idx: usize, title: &str) -> bool {
        match self.doc.sheets.get(idx) {
            Some(s) if s.title != title => {}
            _ => return false,
        }
        self.checkpoint(Some(&format!("sheet:{idx}")));
        self.doc.sheets[idx].title = title.to_string();
        true
    }

    /// Switching sheets is navigation, not an edit: no undo step.
    pub fn select_sheet(&mut self, idx: usize) {
        if idx < self.doc.sheets.len() {
            self.active = idx;
            self.last_tag = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn editor() -> (Editor, TopicId) {
        let ed = Editor::new(Document::from_root(Topic::new("root")));
        let root = ed.root().id.clone();
        (ed, root)
    }

    #[test]
    fn add_undo_redo() {
        let (mut ed, root) = editor();
        let a = ed.add_child(&root, "a").unwrap();
        ed.add_sibling(&a, "b").unwrap();
        assert_eq!(ed.root().shape(), "root\n  a\n  b\n");
        assert!(ed.undo());
        assert_eq!(ed.root().shape(), "root\n  a\n");
        assert!(ed.undo());
        assert_eq!(ed.root().shape(), "root\n");
        assert!(!ed.undo());
        assert!(ed.redo());
        assert!(ed.redo());
        assert_eq!(ed.root().shape(), "root\n  a\n  b\n");
        assert!(!ed.redo());
    }

    #[test]
    fn typing_is_one_undo_step() {
        let (mut ed, root) = editor();
        let a = ed.add_child(&root, "").unwrap();
        for s in ["h", "he", "hel", "hello"] {
            ed.set_title(&a, s);
        }
        ed.break_coalescing();
        assert_eq!(ed.topic(&a).unwrap().title, "hello");
        ed.undo();
        assert_eq!(ed.topic(&a).unwrap().title, "");
    }

    #[test]
    fn new_edit_clears_redo() {
        let (mut ed, root) = editor();
        ed.add_child(&root, "a");
        ed.undo();
        ed.add_child(&root, "b");
        assert!(!ed.can_redo());
    }

    #[test]
    fn move_rules() {
        let (mut ed, root) = editor();
        let a = ed.add_child(&root, "a").unwrap();
        let b = ed.add_child(&a, "b").unwrap();
        // cannot move into own subtree, nor move the root
        assert!(!ed.move_topic(&a, &b, 0));
        assert!(!ed.move_topic(&root, &a, 0));
        assert!(ed.move_topic(&b, &root, 0));
        assert_eq!(ed.root().shape(), "root\n  b\n  a\n");
    }

    #[test]
    fn indent_outdent_shift() {
        let (mut ed, root) = editor();
        let a = ed.add_child(&root, "a").unwrap();
        let b = ed.add_child(&root, "b").unwrap();
        let c = ed.add_child(&root, "c").unwrap();
        assert!(ed.indent(&b));
        assert_eq!(ed.root().shape(), "root\n  a\n    b\n  c\n");
        assert!(!ed.indent(&a));
        assert!(ed.outdent(&b));
        assert_eq!(ed.root().shape(), "root\n  a\n  b\n  c\n");
        assert!(ed.shift(&c, -1));
        assert_eq!(ed.root().shape(), "root\n  a\n  c\n  b\n");
        assert!(!ed.shift(&a, -1));
    }

    #[test]
    fn delete_selects_neighbour() {
        let (mut ed, root) = editor();
        let a = ed.add_child(&root, "a").unwrap();
        let b = ed.add_child(&root, "b").unwrap();
        assert_eq!(ed.delete(&b), Some(a.clone()));
        assert_eq!(ed.delete(&a), Some(root.clone()));
        assert_eq!(ed.delete(&root), None);
    }

    #[test]
    fn style_drag_is_one_step() {
        let (mut ed, root) = editor();
        for s in [12.0, 14.0, 16.0] {
            ed.set_style(&root, "size", |st| st.font_size = Some(s));
        }
        ed.undo();
        assert_eq!(ed.root().style.font_size, None);
    }

    #[test]
    fn many_topics_one_step() {
        let (mut ed, root) = editor();
        let a = ed.add_child(&root, "a").unwrap();
        let a1 = ed.add_child(&a, "a1").unwrap();
        let b = ed.add_child(&root, "b").unwrap();
        let c = ed.add_child(&root, "c").unwrap();

        // style: one undo step for all
        assert!(ed.set_style_many(&[a.clone(), b.clone()], "bold", |s| s.bold = Some(true)));
        assert_eq!(ed.topic(&b).unwrap().style.bold, Some(true));
        ed.undo();
        assert_eq!(ed.topic(&a).unwrap().style.bold, None);
        assert_eq!(ed.topic(&b).unwrap().style.bold, None);

        // top_level drops the root, duplicates and topics inside others
        let ids = [root.clone(), a1.clone(), a.clone(), b.clone(), b.clone()];
        assert_eq!(ed.top_level(&ids), vec![a.clone(), b.clone()]);

        // move: a and b under c, one step; a topic can't move into itself
        assert_eq!(ed.move_many(&[a.clone(), b.clone(), c.clone()], &c), 2);
        assert_eq!(ed.root().shape(), "root\n  c\n    a\n      a1\n    b\n");
        ed.undo();
        assert_eq!(ed.root().shape(), "root\n  a\n    a1\n  b\n  c\n");

        // delete: one step
        assert_eq!(ed.delete_many(&[a1.clone(), b.clone(), c.clone()]), Some(a.clone()));
        assert_eq!(ed.root().shape(), "root\n  a\n");
        ed.undo();
        assert_eq!(ed.root().count(), 5);

        // collapse
        assert!(ed.set_collapsed_many(&[a.clone(), b.clone()], true));
        assert!(ed.topic(&a).unwrap().collapsed);
        assert!(!ed.topic(&b).unwrap().collapsed); // no children
    }

    #[test]
    fn sheets() {
        let (mut ed, _) = editor();
        ed.add_sheet();
        assert_eq!(ed.active, 1);
        assert!(ed.delete_sheet(1));
        assert!(!ed.delete_sheet(0));
        ed.undo();
        assert_eq!(ed.doc.sheets.len(), 2);
    }

    #[test]
    fn history_byte_budget_evicts_old_entries_and_keeps_min_undo() {
        let mut root = Topic::new("Big");
        // ~1.5 MiB per snapshot so >11 snapshots exceed 16 MiB budget.
        root.notes = Some("x".repeat(1_500_000));
        let mut ed = Editor::new(Document::from_root(root));
        let root_id = ed.root().id.clone();

        for i in 0..16 {
            ed.set_title(&root_id, &format!("Big {i}"));
            ed.break_coalescing();
        }
        assert!(ed.undo.len() >= MIN_UNDO_STEPS, "expected >= {MIN_UNDO_STEPS} undo steps, got {}", ed.undo.len());
        assert!(ed.undo.len() <= 12, "expected byte budget eviction, got {} undo steps", ed.undo.len());
        let total: usize = ed.undo.iter().map(|(d, _)| d.approx_bytes()).sum();
        assert!(total <= MAX_HISTORY_BYTES + 2_000_000, "unexpected total bytes: {total}");
    }

    #[test]
    fn fold_is_transient_by_default_and_recorded_when_enabled() {
        let (mut ed, root) = editor();
        let a = ed.add_child(&root, "a").unwrap();
        let _a1 = ed.add_child(&a, "a1").unwrap();
        let saved_rev = ed.revision;
        let view_rev = ed.view_revision;

        // Default (transient): does not bump revision, does bump view_revision.
        assert!(ed.set_collapsed(&a, true));
        assert!(ed.topic(&a).unwrap().collapsed);
        assert_eq!(ed.revision, saved_rev);
        assert_eq!(ed.view_revision, view_rev + 1);

        assert!(ed.expand_all());
        assert!(!ed.topic(&a).unwrap().collapsed);
        assert_eq!(ed.revision, saved_rev);
        assert_eq!(ed.view_revision, view_rev + 2);
        // No-op when nothing is collapsed.
        assert!(!ed.expand_all());
        assert_eq!(ed.view_revision, view_rev + 2);

        // Recorded mode: marks document dirty and participates in undo.
        assert!(ed.set_collapsed_with_history(&a, true, true));
        assert!(ed.topic(&a).unwrap().collapsed);
        assert_eq!(ed.revision, saved_rev + 1);
        assert!(ed.undo());
        assert!(!ed.topic(&a).unwrap().collapsed);
    }

    #[test]
    fn move_topic_and_move_many_at_reorder_siblings() {
        let (mut ed, root) = editor();
        let a = ed.add_child(&root, "a").unwrap();
        let b = ed.add_child(&root, "b").unwrap();
        let c = ed.add_child(&root, "c").unwrap();
        let d = ed.add_child(&root, "d").unwrap();
        let rev0 = ed.revision;

        // No-op moves must not record undo steps or bump revision.
        assert!(!ed.move_topic(&b, &root, 1));
        assert!(!ed.move_topic(&b, &root, 2));
        assert_eq!(ed.revision, rev0);

        // Move a down between c and d (before index 3).
        assert!(ed.move_topic(&a, &root, 3));
        assert_eq!(ed.root().shape(), "root\n  b\n  c\n  a\n  d\n");
        assert!(ed.undo());
        assert_eq!(ed.root().shape(), "root\n  a\n  b\n  c\n  d\n");

        // Move multiple siblings [c, d] to the top in one undo step.
        assert_eq!(ed.move_many_at(&[c.clone(), d.clone()], &root, 0), 2);
        assert_eq!(ed.root().shape(), "root\n  c\n  d\n  a\n  b\n");

        // Re-dropping [c, d] at the top is a no-op.
        let rev1 = ed.revision;
        assert_eq!(ed.move_many_at(&[c, d], &root, 0), 0);
        assert_eq!(ed.revision, rev1);

        assert!(ed.undo());
        assert_eq!(ed.root().shape(), "root\n  a\n  b\n  c\n  d\n");
        let _ = b;
    }

    #[test]
    fn collapse_and_expand_by_layer() {
        let (mut ed, root) = editor();
        let a = ed.add_child(&root, "a").unwrap();
        let a1 = ed.add_child(&a, "a1").unwrap();
        let _a1x = ed.add_child(&a1, "a1x").unwrap();
        let b = ed.add_child(&root, "b").unwrap();
        let _b1 = ed.add_child(&b, "b1").unwrap();

        assert!(ed.can_collapse_layer());
        assert!(!ed.can_expand_layer());

        // Collapse depth 2 (hides a1x).
        assert!(ed.collapse_layer());
        assert_eq!(ed.root().visible_order().len(), 5); // root, a, a1, b, b1
        assert!(ed.topic(&a1).unwrap().collapsed);
        assert!(!ed.topic(&a).unwrap().collapsed);

        // Collapse depth 1 (hides a1 and b1).
        assert!(ed.collapse_layer());
        assert_eq!(ed.root().visible_order().len(), 3); // root, a, b
        assert!(ed.topic(&a).unwrap().collapsed);
        assert!(ed.topic(&b).unwrap().collapsed);

        // Collapse depth 0 (shows only root).
        assert!(ed.collapse_layer());
        assert_eq!(ed.root().visible_order().len(), 1);
        assert!(!ed.can_collapse_layer());
        assert!(!ed.collapse_layer());

        // Expand layer by layer back out.
        assert!(ed.expand_layer());
        assert_eq!(ed.root().visible_order().len(), 3);
        assert!(ed.expand_layer());
        assert_eq!(ed.root().visible_order().len(), 5);
        assert!(ed.expand_layer());
        assert_eq!(ed.root().visible_order().len(), 6);
        assert!(!ed.can_expand_layer());
        assert!(!ed.expand_layer());
    }
}
