//! Positions every visible topic. Coordinates are in map units with the
//! central topic around the origin; the canvas and exporters transform them.
//!
//! Every layout gives each subtree its own band (vertical for horizontal
//! layouts, horizontal for the tree), so topics never overlap.

mod horizontal;
mod mindmap;
mod timeline;
mod tree;

use std::collections::HashMap;

use crate::model::{BubbleShape, LayoutKind, Sheet, Topic, TopicId};
use crate::theme::{self, Theme};

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }
    pub fn right(&self) -> f32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }
    pub fn cx(&self) -> f32 {
        self.x + self.w / 2.0
    }
    pub fn cy(&self) -> f32 {
        self.y + self.h / 2.0
    }
    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.right() && py >= self.y && py <= self.bottom()
    }
    pub fn intersects(&self, o: &Rect) -> bool {
        self.x < o.right() && o.x < self.right() && self.y < o.bottom() && o.y < self.bottom()
    }
    pub fn union(&self, o: &Rect) -> Rect {
        let x = self.x.min(o.x);
        let y = self.y.min(o.y);
        Rect::new(x, y, self.right().max(o.right()) - x, self.bottom().max(o.bottom()) - y)
    }
    pub fn expand(&self, m: f32) -> Rect {
        Rect::new(self.x - m, self.y - m, self.w + 2.0 * m, self.h + 2.0 * m)
    }
}

/// Which way a topic grows from its parent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Center,
    Right,
    Left,
    Down,
    Up,
}

/// How the line into a topic is routed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Link {
    /// From the parent's side facing the topic (by `Side`), in the sheet's line style.
    Auto,
    /// Down a spine below the parent's centre, then across to the topic.
    Spine,
    /// Straight along the row from `from` (the previous topic in the row).
    Chain { from: (f32, f32) },
    /// Up or down a stem from the parent's centre, then right to the topic.
    Stem,
}

#[derive(Clone, Debug)]
pub struct Node {
    pub id: TopicId,
    pub parent: Option<TopicId>,
    pub rect: Rect,
    pub depth: usize,
    pub branch: usize,
    pub side: Side,
    pub link: Link,
    /// Collapsed with children hidden.
    pub folded_children: usize,
}

/// Measures a title. Returns (width, height) in map units.
pub trait Measure {
    fn measure(&self, text: &str, size: f32, bold: bool) -> (f32, f32);
}

/// Font-independent estimate, used for exports and tests.
pub struct ApproxMeasure;

impl Measure for ApproxMeasure {
    fn measure(&self, text: &str, size: f32, bold: bool) -> (f32, f32) {
        let per = if bold { 0.58 } else { 0.54 };
        let lines: Vec<&str> = text.split('\n').collect();
        let w = lines
            .iter()
            .map(|l| {
                l.chars()
                    .map(|c| if c.is_ascii() { 1.0 } else if c.len_utf8() >= 3 { 1.8 } else { 1.1 })
                    .sum::<f32>()
            })
            .fold(0.0, f32::max)
            * size
            * per;
        (w, lines.len() as f32 * size * 1.25)
    }
}

#[derive(Clone, Debug, Default)]
pub struct Layout {
    pub nodes: Vec<Node>,
    index: HashMap<TopicId, usize>,
    pub bounds: Rect,
}

impl Layout {
    pub fn node(&self, id: &str) -> Option<&Node> {
        self.index.get(id).map(|&i| &self.nodes[i])
    }

    /// Topmost topic under the point.
    pub fn hit(&self, x: f32, y: f32) -> Option<&Node> {
        self.nodes.iter().rev().find(|n| n.rect.contains(x, y))
    }

    /// Nearest topic in a direction (dx, dy are -1/0/1), for arrow-key moves.
    pub fn neighbour(&self, id: &str, dx: f32, dy: f32) -> Option<&Node> {
        let from = self.node(id)?;
        let (fx, fy) = (from.rect.cx(), from.rect.cy());
        self.nodes
            .iter()
            .filter(|n| n.id != from.id)
            .filter_map(|n| {
                let (vx, vy) = (n.rect.cx() - fx, n.rect.cy() - fy);
                let along = vx * dx + vy * dy;
                if along <= 1.0 {
                    return None;
                }
                let across = (vx * dy - vy * dx).abs();
                Some((along + across * 2.5, n))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, n)| n)
    }
}

/// Where a topic's branches leave it, just outside its box. The fold button
/// and the folded-count badge sit here.
pub fn junction(n: &Node, kind: LayoutKind) -> (f32, f32) {
    let r = n.rect;
    match (n.side, kind) {
        (Side::Left, _) => (r.x - 10.0, r.cy()),
        (Side::Up, _) => (r.cx(), r.y - 10.0),
        (Side::Down, _) | (Side::Center, LayoutKind::Tree | LayoutKind::TimelineDown) => (r.cx(), r.bottom() + 10.0),
        _ => (r.right() + 10.0, r.cy()),
    }
}

/// Horizontal space reserved on a topic bubble for its clickable link badge.
pub const LINK_BADGE_PAD: f32 = 22.0;

/// Position of a linked topic's clickable badge (`↗`) in map coordinates.
pub fn link_badge_rect(rect: Rect, has_labels: bool) -> Rect {
    let label_h = if has_labels { 18.0 } else { 0.0 };
    let size = 16.0;
    let cy = rect.y + (rect.h - label_h) / 2.0;
    Rect::new(rect.right() - size - 6.0, cy - size / 2.0, size, size)
}

/// Size of a topic box: text plus padding by depth, grown so the text fits
/// inside its bubble shape.
pub fn topic_size(m: &dyn Measure, t: &Topic, depth: usize, theme: &Theme) -> (f32, f32) {
    let r = theme.resolve(&t.style, depth, 0);
    let text = if t.title.is_empty() { " " } else { &t.title };
    let (tw, th) = m.measure(text, r.font_size, r.bold);
    let label_h = if t.labels.is_empty() { 0.0 } else { 18.0 };
    let link_w = if t.has_link() { LINK_BADGE_PAD } else { 0.0 };
    let (tw, th) = (tw + link_w, th + label_h);
    let (px, py) = match depth {
        0 => (26.0, 15.0),
        1 => (18.0, 10.0),
        _ => (12.0, 7.0),
    };
    let (w, h) = match r.shape {
        // An ellipse through the corners of the text box is √2 times larger.
        BubbleShape::Ellipse => (tw * 1.42 + px, th * 1.42 + py),
        // The text box's corners must stay inside the diamond's edges.
        BubbleShape::Diamond => (tw * 1.5 + 2.0 * px, th * 3.0 + py),
        BubbleShape::Hexagon => {
            let h = th + 2.0 * py;
            (tw + 2.0 * px + h * 0.7, h)
        }
        BubbleShape::Capsule => {
            let h = th + 2.0 * py;
            (tw + 2.0 * px + h * 0.4, h)
        }
        BubbleShape::Double => (tw + 2.0 * px + 8.0, th + 2.0 * py + 8.0),
        BubbleShape::TextOnly => (tw + 12.0, th + 8.0),
        _ => (tw + 2.0 * px, th + 2.0 * py),
    };
    (w.max(48.0), h)
}

pub(crate) struct Ctx {
    pub sizes: HashMap<TopicId, (f32, f32)>,
    pub out: Vec<Node>,
}

impl Ctx {
    fn new(m: &dyn Measure, theme: &Theme, root: &Topic) -> Self {
        let mut sizes = HashMap::new();
        root.walk(0, &mut |t, d| {
            sizes.insert(t.id.clone(), topic_size(m, t, d, theme));
        });
        Self { sizes, out: Vec::new() }
    }

    pub fn size(&self, t: &Topic) -> (f32, f32) {
        self.sizes[&t.id]
    }

    pub fn visible_children(t: &Topic) -> &[Topic] {
        if t.collapsed {
            &[]
        } else {
            &t.children
        }
    }

    pub fn push(&mut self, t: &Topic, parent: Option<&Topic>, rect: Rect, depth: usize, branch: usize, side: Side) {
        self.out.push(Node {
            id: t.id.clone(),
            parent: parent.map(|p| p.id.clone()),
            rect,
            depth,
            branch,
            side,
            link: Link::Auto,
            folded_children: if t.collapsed { t.children.len() } else { 0 },
        });
    }

    /// Changes how the line into an already placed topic is routed.
    pub fn set_link(&mut self, id: &str, link: Link) {
        if let Some(n) = self.out.iter_mut().rev().find(|n| n.id == id) {
            n.link = link;
        }
    }
}

pub fn layout_sheet(sheet: &Sheet, m: &dyn Measure) -> Layout {
    let theme = theme::by_name(&sheet.theme);
    let mut ctx = Ctx::new(m, &theme, &sheet.root);
    match sheet.layout {
        LayoutKind::MindMap => mindmap::layout(&mut ctx, &sheet.root),
        LayoutKind::Logic => horizontal::layout_logic(&mut ctx, &sheet.root),
        LayoutKind::Tree => tree::layout(&mut ctx, &sheet.root),
        LayoutKind::TimelineDown => timeline::layout_down(&mut ctx, &sheet.root),
        LayoutKind::TimelineAcross => timeline::layout_across(&mut ctx, &sheet.root),
    }
    let nodes = ctx.out;
    let bounds = nodes.iter().map(|n| n.rect).reduce(|a, b| a.union(&b)).unwrap_or_default();
    let index = nodes.iter().enumerate().map(|(i, n)| (n.id.clone(), i)).collect();
    Layout { nodes, index, bounds }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{LayoutKind, Sheet, Topic};

    fn big_tree() -> Topic {
        let mut n = 0;
        let mut mk = |depth: usize| {
            n += 1;
            let title = if depth.is_multiple_of(2) { format!("Topic {n}") } else { format!("A longer topic title {n}\nwith two lines") };
            Topic::new(title)
        };
        let mut root = mk(0);
        for i in 0..7 {
            let mut a = mk(1);
            for j in 0..(i % 4 + 1) {
                let mut b = mk(2);
                for _ in 0..(j % 3) {
                    b.children.push(mk(3));
                }
                a.children.push(b);
            }
            root.children.push(a);
        }
        root
    }

    fn assert_no_overlap(kind: LayoutKind) {
        let mut sheet = Sheet::new("s", big_tree());
        sheet.layout = kind;
        let l = layout_sheet(&sheet, &ApproxMeasure);
        assert_eq!(l.nodes.len(), sheet.root.count());
        for (i, a) in l.nodes.iter().enumerate() {
            for b in &l.nodes[i + 1..] {
                assert!(!a.rect.intersects(&b.rect), "{kind:?}: {:?} overlaps {:?}", a.rect, b.rect);
            }
        }
    }

    #[test]
    fn mindmap_no_overlap() {
        assert_no_overlap(LayoutKind::MindMap);
    }

    #[test]
    fn logic_no_overlap() {
        assert_no_overlap(LayoutKind::Logic);
    }

    #[test]
    fn tree_no_overlap() {
        assert_no_overlap(LayoutKind::Tree);
    }

    #[test]
    fn timelines_no_overlap() {
        assert_no_overlap(LayoutKind::TimelineDown);
        assert_no_overlap(LayoutKind::TimelineAcross);
    }

    #[test]
    fn shapes_no_overlap() {
        // Every bubble shape changes topic sizes; layouts must still keep apart.
        for (i, shape) in crate::model::BubbleShape::ALL.into_iter().enumerate() {
            let mut root = big_tree();
            let n = root.children.len();
            root.children[i % n].style.shape = Some(shape);
            root.children[(i + 1) % n].children[0].style.shape = Some(shape);
            for kind in LayoutKind::ALL {
                let mut sheet = Sheet::new("s", root.clone());
                sheet.layout = kind;
                let l = layout_sheet(&sheet, &ApproxMeasure);
                for (j, a) in l.nodes.iter().enumerate() {
                    for b in &l.nodes[j + 1..] {
                        assert!(!a.rect.intersects(&b.rect), "{kind:?} {shape:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn timeline_across_alternates() {
        let mut sheet = Sheet::new("s", big_tree());
        sheet.layout = LayoutKind::TimelineAcross;
        let l = layout_sheet(&sheet, &ApproxMeasure);
        let mains: Vec<&Node> = l.nodes.iter().filter(|n| n.depth == 1).collect();
        // Main topics run left to right in child order, on one row.
        assert!(mains.windows(2).all(|w| w[0].rect.right() < w[1].rect.x));
        assert!(mains.iter().all(|m| m.rect.cy().abs() < 0.01));
        // First main topic's subtopics are above the row, the second's below.
        let above = l.nodes.iter().filter(|n| n.parent.as_ref() == Some(&mains[0].id)).all(|n| n.rect.bottom() < 0.0);
        let below = l.nodes.iter().filter(|n| n.parent.as_ref() == Some(&mains[1].id)).all(|n| n.rect.y > 0.0);
        assert!(above && below);
    }

    #[test]
    fn mindmap_uses_both_sides() {
        let sheet = Sheet::new("s", big_tree());
        let l = layout_sheet(&sheet, &ApproxMeasure);
        assert!(l.nodes.iter().any(|n| n.side == Side::Left));
        assert!(l.nodes.iter().any(|n| n.side == Side::Right));
    }

    #[test]
    fn collapsed_children_hidden() {
        let mut root = big_tree();
        root.children[3].collapsed = true;
        let hidden = root.children[3].count() - 1;
        let total = root.count();
        let l = layout_sheet(&Sheet::new("s", root), &ApproxMeasure);
        assert_eq!(l.nodes.len(), total - hidden);
    }

    #[test]
    fn neighbour_moves_right() {
        let mut sheet = Sheet::new("s", big_tree());
        sheet.layout = LayoutKind::Logic;
        let l = layout_sheet(&sheet, &ApproxMeasure);
        let root = &sheet.root.id;
        let n = l.neighbour(root, 1.0, 0.0).unwrap();
        assert_eq!(n.depth, 1);
    }
}
