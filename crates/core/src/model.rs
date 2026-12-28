//! The document model: a document holds sheets, each sheet holds one topic tree.

use serde::{Deserialize, Serialize};

pub type TopicId = String;

pub fn new_id() -> TopicId {
    uuid::Uuid::new_v4().simple().to_string()
}

/// RGBA colour, 8 bits per channel.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    #[serde(default = "opaque")]
    pub a: u8,
}

fn opaque() -> u8 {
    255
}

impl Color {
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }
    pub const TRANSPARENT: Color = Color { r: 0, g: 0, b: 0, a: 0 };

    pub fn to_hex(self) -> String {
        format!("#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
    }

    pub fn from_hex(s: &str) -> Option<Self> {
        let s = s.trim().trim_start_matches('#');
        let v = |i: usize| u8::from_str_radix(s.get(i..i + 2)?, 16).ok();
        match s.len() {
            6 => Some(Self::rgb(v(0)?, v(2)?, v(4)?)),
            8 => Some(Self { r: v(0)?, g: v(2)?, b: v(4)?, a: v(6)? }),
            _ => None,
        }
    }

    /// Mix towards white (`t` > 0) or black (`t` < 0).
    pub fn shade(self, t: f32) -> Self {
        let f = |c: u8| {
            let c = c as f32;
            let out = if t >= 0.0 { c + (255.0 - c) * t } else { c * (1.0 + t) };
            out.round().clamp(0.0, 255.0) as u8
        };
        Self { r: f(self.r), g: f(self.g), b: f(self.b), a: self.a }
    }

    pub fn luminance(self) -> f32 {
        (0.299 * self.r as f32 + 0.587 * self.g as f32 + 0.114 * self.b as f32) / 255.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum LayoutKind {
    /// Branches on both sides of the central topic.
    #[default]
    MindMap,
    /// All branches to the right.
    Logic,
    /// Branches downwards, like an org chart.
    Tree,
    /// A spine runs down from the central topic; main topics alternate
    /// left and right of it.
    TimelineDown,
    /// Main topics in a row to the right of the central topic; their
    /// subtopics alternate above and below the row.
    TimelineAcross,
}

impl LayoutKind {
    pub const ALL: [LayoutKind; 5] =
        [LayoutKind::MindMap, LayoutKind::Logic, LayoutKind::Tree, LayoutKind::TimelineDown, LayoutKind::TimelineAcross];
    pub fn label(self) -> &'static str {
        match self {
            LayoutKind::MindMap => "Mind map",
            LayoutKind::Logic => "Logic chart",
            LayoutKind::Tree => "Tree (down)",
            LayoutKind::TimelineDown => "Timeline (down)",
            LayoutKind::TimelineAcross => "Timeline (across)",
        }
    }
}

/// Outline drawn around a topic's text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BubbleShape {
    Rounded,
    Rectangle,
    Capsule,
    Ellipse,
    Diamond,
    Hexagon,
    /// Rounded box with a second outline inside it.
    Double,
    /// No box, just a line under the text.
    Underline,
    /// Text only, no outline at all.
    TextOnly,
}

impl BubbleShape {
    pub const ALL: [BubbleShape; 9] = [
        BubbleShape::Rounded,
        BubbleShape::Rectangle,
        BubbleShape::Capsule,
        BubbleShape::Ellipse,
        BubbleShape::Diamond,
        BubbleShape::Hexagon,
        BubbleShape::Double,
        BubbleShape::Underline,
        BubbleShape::TextOnly,
    ];
    pub fn label(self) -> &'static str {
        match self {
            BubbleShape::Rounded => "Rounded",
            BubbleShape::Rectangle => "Rectangle",
            BubbleShape::Capsule => "Capsule",
            BubbleShape::Ellipse => "Ellipse",
            BubbleShape::Diamond => "Diamond",
            BubbleShape::Hexagon => "Hexagon",
            BubbleShape::Double => "Double outline",
            BubbleShape::Underline => "Underline",
            BubbleShape::TextOnly => "Text only",
        }
    }
    /// Shapes without a box behind the text.
    pub fn is_open(self) -> bool {
        matches!(self, BubbleShape::Underline | BubbleShape::TextOnly)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum EdgeStyle {
    #[default]
    Curved,
    Straight,
    Elbow,
}

impl EdgeStyle {
    pub const ALL: [EdgeStyle; 3] = [EdgeStyle::Curved, EdgeStyle::Straight, EdgeStyle::Elbow];
    pub fn label(self) -> &'static str {
        match self {
            EdgeStyle::Curved => "Curved",
            EdgeStyle::Straight => "Straight",
            EdgeStyle::Elbow => "Elbow",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum TextAlign {
    Left,
    #[default]
    Center,
    Right,
}

impl TextAlign {
    pub const ALL: [TextAlign; 3] = [TextAlign::Left, TextAlign::Center, TextAlign::Right];
    pub fn label(self) -> &'static str {
        match self {
            TextAlign::Left => "Left",
            TextAlign::Center => "Center",
            TextAlign::Right => "Right",
        }
    }
}

/// Per-topic overrides. `None` means "use the theme".
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TopicStyle {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_color: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_size: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bold: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub italic: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub underline: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strikethrough: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_align: Option<TextAlign>,
    /// Per-topic wrap width in map units.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_width: Option<f32>,
    /// Style of the lines from this topic to its children.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line_style: Option<EdgeStyle>,
    /// Colour of this topic's branch: the line into it and every line below
    /// it, unless a topic further down sets its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line_color: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shape: Option<BubbleShape>,
}

impl TopicStyle {
    pub fn is_empty(&self) -> bool {
        *self == TopicStyle::default()
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Topic {
    pub id: TopicId,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub labels: Vec<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub collapsed: bool,
    #[serde(default, skip_serializing_if = "TopicStyle::is_empty")]
    pub style: TopicStyle,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<Topic>,
}

impl Topic {
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            id: new_id(),
            title: title.into(),
            notes: None,
            link: None,
            labels: Vec::new(),
            collapsed: false,
            style: TopicStyle::default(),
            children: Vec::new(),
        }
    }

    pub fn with_children(mut self, children: Vec<Topic>) -> Self {
        self.children = children;
        self
    }

    /// Primary link target for this topic: its explicit `link` field, or the
    /// first inline wikilink / Markdown link in its title.
    pub fn effective_link(&self) -> Option<String> {
        if let Some(l) = self.link.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            return Some(l.to_string());
        }
        crate::io::markdown::extract_inline_links(&self.title).into_iter().next().map(|l| l.target)
    }

    pub fn has_link(&self) -> bool {
        self.effective_link().is_some()
    }

    pub fn find(&self, id: &str) -> Option<&Topic> {
        if self.id == id {
            return Some(self);
        }
        self.children.iter().find_map(|c| c.find(id))
    }

    pub fn find_mut(&mut self, id: &str) -> Option<&mut Topic> {
        if self.id == id {
            return Some(self);
        }
        self.children.iter_mut().find_map(|c| c.find_mut(id))
    }

    /// Path of child indices from `self` to the topic, or `None`.
    pub fn path_to(&self, id: &str) -> Option<Vec<usize>> {
        if self.id == id {
            return Some(Vec::new());
        }
        for (i, c) in self.children.iter().enumerate() {
            if let Some(mut p) = c.path_to(id) {
                p.insert(0, i);
                return Some(p);
            }
        }
        None
    }

    /// Parent id and index of the topic within the parent.
    pub fn parent_of(&self, id: &str) -> Option<(TopicId, usize)> {
        for (i, c) in self.children.iter().enumerate() {
            if c.id == id {
                return Some((self.id.clone(), i));
            }
            if let Some(found) = c.parent_of(id) {
                return Some(found);
            }
        }
        None
    }

    pub fn depth_of(&self, id: &str) -> Option<usize> {
        self.path_to(id).map(|p| p.len())
    }

    pub fn contains(&self, id: &str) -> bool {
        self.find(id).is_some()
    }

    pub fn count(&self) -> usize {
        1 + self.children.iter().map(Topic::count).sum::<usize>()
    }

    /// Depth-first, pre-order visit with depth.
    pub fn walk<'a>(&'a self, depth: usize, f: &mut impl FnMut(&'a Topic, usize)) {
        f(self, depth);
        for c in &self.children {
            c.walk(depth + 1, f);
        }
    }

    /// Visible topics in outline order (children of collapsed topics skipped).
    pub fn visible_order(&self) -> Vec<(TopicId, usize)> {
        fn go(t: &Topic, d: usize, out: &mut Vec<(TopicId, usize)>) {
            out.push((t.id.clone(), d));
            if !t.collapsed {
                for c in &t.children {
                    go(c, d + 1, out);
                }
            }
        }
        let mut out = Vec::new();
        go(self, 0, &mut out);
        out
    }

    /// Titles and structure only, for comparing trees in tests.
    pub fn shape(&self) -> String {
        let mut s = String::new();
        self.walk(0, &mut |t, d| {
            s.push_str(&"  ".repeat(d));
            s.push_str(&t.title);
            s.push('\n');
        });
        s
    }

    /// Give every topic in this subtree a fresh id (used when pasting).
    pub fn reassign_ids(&mut self) {
        self.id = new_id();
        for c in &mut self.children {
            c.reassign_ids();
        }
    }

    /// True if this topic (with children) or any descendant is currently collapsed.
    pub fn any_collapsed(&self) -> bool {
        (!self.children.is_empty() && self.collapsed)
            || self.children.iter().any(Topic::any_collapsed)
    }

    /// Expands this topic and every descendant.
    pub fn expand_all(&mut self) {
        self.collapsed = false;
        for c in &mut self.children {
            c.expand_all();
        }
    }

    /// Shows exactly `max_layers` layers (1 = central topic only,
    /// 2 = central + main subtopics, etc.), expanding shallower topics and
    /// collapsing the outermost visible layer when it has children.
    pub fn collapse_beyond_layers(&mut self, max_layers: usize) {
        fn go(t: &mut Topic, depth: usize, max_layers: usize) {
            if t.children.is_empty() {
                t.collapsed = false;
                return;
            }
            if depth + 1 >= max_layers {
                t.collapsed = true;
            } else {
                t.collapsed = false;
                for c in &mut t.children {
                    go(c, depth + 1, max_layers);
                }
            }
        }
        go(self, 0, max_layers.max(1));
    }

    /// Rough heap + struct memory footprint in bytes, used to bound history caches.
    pub fn approx_bytes(&self) -> usize {
        std::mem::size_of::<Topic>()
            + self.id.len()
            + self.title.len()
            + self.notes.as_ref().map_or(0, String::len)
            + self.link.as_ref().map_or(0, String::len)
            + self.labels.iter().map(|l| std::mem::size_of::<String>() + l.len()).sum::<usize>()
            + self.children.iter().map(Topic::approx_bytes).sum::<usize>()
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Sheet {
    pub id: String,
    pub title: String,
    pub root: Topic,
    #[serde(default)]
    pub layout: LayoutKind,
    #[serde(default = "default_theme")]
    pub theme: String,
    #[serde(default)]
    pub edge_style: EdgeStyle,
}

fn default_theme() -> String {
    crate::theme::DEFAULT_THEME.to_string()
}

impl Sheet {
    pub fn new(title: impl Into<String>, root: Topic) -> Self {
        Self {
            id: new_id(),
            title: title.into(),
            root,
            layout: LayoutKind::default(),
            theme: default_theme(),
            edge_style: EdgeStyle::default(),
        }
    }

    pub fn blank(n: usize) -> Self {
        let root = Topic::new("Central Topic").with_children(vec![
            Topic::new("Idea 1"),
            Topic::new("Idea 2"),
            Topic::new("Idea 3"),
        ]);
        Self::new(format!("Sheet {n}"), root)
    }

    pub fn approx_bytes(&self) -> usize {
        std::mem::size_of::<Sheet>()
            + self.id.len()
            + self.title.len()
            + self.theme.len()
            + self.root.approx_bytes()
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Document {
    pub sheets: Vec<Sheet>,
}

impl Default for Document {
    fn default() -> Self {
        Self { sheets: vec![Sheet::blank(1)] }
    }
}

impl Document {
    pub fn from_root(root: Topic) -> Self {
        Self { sheets: vec![Sheet::new("Sheet 1", root)] }
    }

    /// True if any topic with children on any sheet is currently collapsed.
    pub fn any_collapsed(&self) -> bool {
        self.sheets.iter().any(|s| s.root.any_collapsed())
    }

    /// Expands every topic on every sheet.
    pub fn expand_all(&mut self) {
        for s in &mut self.sheets {
            s.root.expand_all();
        }
    }

    /// Applies a default visible layer depth across every sheet in the document.
    /// `None` expands all layers; `Some(1)` shows only the central topic.
    pub fn apply_max_visible_layers(&mut self, max_layers: Option<usize>) {
        match max_layers {
            Some(n) => {
                for s in &mut self.sheets {
                    s.root.collapse_beyond_layers(n);
                }
            }
            None => self.expand_all(),
        }
    }

    /// Returns a copy of this document with every branch expanded.
    pub fn expanded_clone(&self) -> Self {
        let mut copy = self.clone();
        copy.expand_all();
        copy
    }

    pub fn approx_bytes(&self) -> usize {
        std::mem::size_of::<Document>() + self.sheets.iter().map(Sheet::approx_bytes).sum::<usize>()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_roundtrip() {
        let c = Color::rgb(0x12, 0xab, 0xef);
        assert_eq!(Color::from_hex(&c.to_hex()), Some(c));
        assert_eq!(Color::from_hex("#zzzzzz"), None);
    }

    #[test]
    fn tree_queries() {
        let a = Topic::new("a");
        let b = Topic::new("b");
        let (aid, bid) = (a.id.clone(), b.id.clone());
        let root = Topic::new("r").with_children(vec![a.with_children(vec![b])]);
        assert_eq!(root.path_to(&bid), Some(vec![0, 0]));
        assert_eq!(root.parent_of(&bid), Some((aid.clone(), 0)));
        assert_eq!(root.depth_of(&aid), Some(1));
        assert_eq!(root.count(), 3);
    }

    #[test]
    fn collapse_beyond_layers_sets_exact_depth() {
        let leaf = Topic::new("leaf");
        let sub = Topic::new("sub").with_children(vec![leaf]);
        let branch = Topic::new("branch").with_children(vec![sub]);
        let mut doc = Document::from_root(Topic::new("root").with_children(vec![branch]));

        doc.apply_max_visible_layers(Some(1));
        assert_eq!(doc.sheets[0].root.visible_order().len(), 1);
        assert!(doc.sheets[0].root.collapsed);

        doc.apply_max_visible_layers(Some(2));
        assert_eq!(doc.sheets[0].root.visible_order().len(), 2);
        assert!(!doc.sheets[0].root.collapsed);
        assert!(doc.sheets[0].root.children[0].collapsed);

        doc.apply_max_visible_layers(Some(3));
        assert_eq!(doc.sheets[0].root.visible_order().len(), 3);

        doc.apply_max_visible_layers(None);
        assert_eq!(doc.sheets[0].root.visible_order().len(), 4);
    }
}
