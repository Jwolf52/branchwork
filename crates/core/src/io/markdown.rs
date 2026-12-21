//! Native Markdown format for Branchwork maps.
//!
//! Plain Markdown files open and save directly: headings (`#`, `##`, `###`) and
//! nested bullet lists (`-`) form the topic tree, and paragraphs under a heading
//! or indented under a list item become that topic's notes.
//!
//! When a map uses features beyond plain Markdown (non-default layout/theme/line
//! style, multiple sheets, topic labels, folding, or per-topic styling), they
//! are stored in unobtrusive HTML comments (`<!-- branchwork ... -->` and
//! `<!-- bw ... -->`) that remain invisible in Markdown viewers and round-trip
//! with full fidelity. Maps with default settings write pure Markdown with no
//! extra comments.

use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};
use serde::{Deserialize, Serialize};

use super::wrap_roots;
use crate::model::{BubbleShape, Color, Document, EdgeStyle, LayoutKind, Sheet, TextAlign, Topic, TopicStyle};

// ---- metadata helpers -------------------------------------------------------

const SHEET_PREFIX: &str = "<!-- branchwork";
const MULTI_SHEET_PREFIX: &str = "<!-- branchwork:sheet";
const TOPIC_PREFIX: &str = "<!-- bw ";

#[derive(Default, Debug, PartialEq, Serialize, Deserialize)]
struct SheetMeta {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    layout: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    theme: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    line_style: Option<String>,
}

impl SheetMeta {
    fn is_empty(&self) -> bool {
        self.title.is_none() && self.layout.is_none() && self.theme.is_none() && self.line_style.is_none()
    }

    fn from_sheet(s: &Sheet, multi_sheet: bool) -> Self {
        let title = if multi_sheet {
            (s.title != s.root.title).then(|| s.title.clone())
        } else {
            (s.title != s.root.title && s.title != "Sheet 1").then(|| s.title.clone())
        };
        let layout = (s.layout != LayoutKind::default()).then(|| layout_name(s.layout).to_string());
        let theme = (s.theme != crate::theme::DEFAULT_THEME).then(|| s.theme.clone());
        let line_style = (s.edge_style != EdgeStyle::default()).then(|| edge_name(s.edge_style).to_string());
        Self { title, layout, theme, line_style }
    }

    fn apply_to(&self, sheet: &mut Sheet) {
        if let Some(t) = &self.title {
            sheet.title = t.clone();
        }
        if let Some(l) = self.layout.as_deref().and_then(parse_layout) {
            sheet.layout = l;
        }
        if let Some(t) = &self.theme {
            sheet.theme = t.clone();
        }
        if let Some(e) = self.line_style.as_deref().and_then(parse_edge) {
            sheet.edge_style = e;
        }
    }
}

#[derive(Default, Debug, PartialEq, Serialize, Deserialize)]
struct CompactStyle {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    fill: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    border: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    text_color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    font_size: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    bold: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    italic: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    underline: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    strikethrough: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    text_align: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    max_width: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    line_style: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    line_color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    shape: Option<String>,
}

impl CompactStyle {
    fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    fn from_style(s: &TopicStyle) -> Self {
        Self {
            fill: s.fill.map(color_str),
            border: s.border.map(color_str),
            text_color: s.text_color.map(color_str),
            font_size: s.font_size,
            bold: s.bold,
            italic: s.italic,
            underline: s.underline,
            strikethrough: s.strikethrough,
            text_align: s.text_align.map(|a| align_name(a).to_string()),
            max_width: s.max_width,
            line_style: s.line_style.map(|e| edge_name(e).to_string()),
            line_color: s.line_color.map(color_str),
            shape: s.shape.map(|sh| shape_name(sh).to_string()),
        }
    }

    fn to_style(&self) -> TopicStyle {
        TopicStyle {
            fill: self.fill.as_deref().and_then(Color::from_hex),
            border: self.border.as_deref().and_then(Color::from_hex),
            text_color: self.text_color.as_deref().and_then(Color::from_hex),
            font_size: self.font_size,
            bold: self.bold,
            italic: self.italic,
            underline: self.underline,
            strikethrough: self.strikethrough,
            text_align: self.text_align.as_deref().and_then(parse_align),
            max_width: self.max_width,
            line_style: self.line_style.as_deref().and_then(parse_edge),
            line_color: self.line_color.as_deref().and_then(Color::from_hex),
            shape: self.shape.as_deref().and_then(parse_shape),
        }
    }
}

#[derive(Default, Debug, PartialEq, Serialize, Deserialize)]
struct TopicMeta {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    labels: Vec<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    collapsed: bool,
    #[serde(default, skip_serializing_if = "CompactStyle::is_empty")]
    style: CompactStyle,
}

impl TopicMeta {
    fn is_empty(&self) -> bool {
        self.labels.is_empty() && !self.collapsed && self.style.is_empty()
    }

    fn from_topic(t: &Topic) -> Self {
        Self {
            labels: t.labels.clone(),
            collapsed: t.collapsed,
            style: CompactStyle::from_style(&t.style),
        }
    }

    fn apply_to(&self, t: &mut Topic) {
        if !self.labels.is_empty() {
            t.labels = self.labels.clone();
        }
        if self.collapsed {
            t.collapsed = true;
        }
        if !self.style.is_empty() {
            t.style = self.style.to_style();
        }
    }
}

fn color_str(c: Color) -> String {
    if c.a == 255 {
        c.to_hex()
    } else {
        format!("{}{:02x}", c.to_hex(), c.a)
    }
}

fn layout_name(l: LayoutKind) -> &'static str {
    match l {
        LayoutKind::MindMap => "mind_map",
        LayoutKind::Logic => "logic_chart",
        LayoutKind::Tree => "tree",
        LayoutKind::TimelineDown => "timeline_down",
        LayoutKind::TimelineAcross => "timeline_across",
    }
}

fn parse_layout(s: &str) -> Option<LayoutKind> {
    match s.to_ascii_lowercase().as_str() {
        "mind_map" | "mindmap" => Some(LayoutKind::MindMap),
        "logic_chart" | "logic" => Some(LayoutKind::Logic),
        "tree" => Some(LayoutKind::Tree),
        "timeline_down" | "timelinedown" => Some(LayoutKind::TimelineDown),
        "timeline_across" | "timelineacross" => Some(LayoutKind::TimelineAcross),
        _ => None,
    }
}

fn edge_name(e: EdgeStyle) -> &'static str {
    match e {
        EdgeStyle::Curved => "curved",
        EdgeStyle::Straight => "straight",
        EdgeStyle::Elbow => "elbow",
    }
}

fn parse_edge(s: &str) -> Option<EdgeStyle> {
    match s.to_ascii_lowercase().as_str() {
        "curved" => Some(EdgeStyle::Curved),
        "straight" => Some(EdgeStyle::Straight),
        "elbow" => Some(EdgeStyle::Elbow),
        _ => None,
    }
}

fn shape_name(s: BubbleShape) -> &'static str {
    match s {
        BubbleShape::Rounded => "rounded",
        BubbleShape::Rectangle => "rectangle",
        BubbleShape::Capsule => "capsule",
        BubbleShape::Ellipse => "ellipse",
        BubbleShape::Diamond => "diamond",
        BubbleShape::Hexagon => "hexagon",
        BubbleShape::Double => "double",
        BubbleShape::Underline => "underline",
        BubbleShape::TextOnly => "text_only",
    }
}

fn parse_shape(s: &str) -> Option<BubbleShape> {
    match s.to_ascii_lowercase().as_str() {
        "rounded" => Some(BubbleShape::Rounded),
        "rectangle" => Some(BubbleShape::Rectangle),
        "capsule" => Some(BubbleShape::Capsule),
        "ellipse" => Some(BubbleShape::Ellipse),
        "diamond" => Some(BubbleShape::Diamond),
        "hexagon" => Some(BubbleShape::Hexagon),
        "double" => Some(BubbleShape::Double),
        "underline" => Some(BubbleShape::Underline),
        "text_only" | "textonly" => Some(BubbleShape::TextOnly),
        _ => None,
    }
}

fn align_name(a: TextAlign) -> &'static str {
    match a {
        TextAlign::Left => "left",
        TextAlign::Center => "center",
        TextAlign::Right => "right",
    }
}

fn parse_align(s: &str) -> Option<TextAlign> {
    match s.to_ascii_lowercase().as_str() {
        "left" => Some(TextAlign::Left),
        "center" | "centre" => Some(TextAlign::Center),
        "right" => Some(TextAlign::Right),
        _ => None,
    }
}

fn parse_comment_json<T: for<'de> Deserialize<'de>>(line: &str, prefix: &str) -> Option<Option<T>> {
    let trimmed = line.trim();
    let rest = trimmed.strip_prefix(prefix)?;
    let inner = rest.strip_suffix("-->")?.trim();
    if inner.is_empty() {
        return Some(None);
    }
    serde_json::from_str::<T>(inner).ok().map(Some)
}

fn parse_topic_meta(html: &str) -> Option<TopicMeta> {
    parse_comment_json::<TopicMeta>(html, TOPIC_PREFIX).flatten()
}

/// Strip leading YAML frontmatter (`---\n...\n---`) so Obsidian/frontmatter
/// headers don't turn into spurious topics.
fn strip_frontmatter(src: &str) -> &str {
    let rest = if let Some(r) = src.strip_prefix("---\n") {
        r
    } else if let Some(r) = src.strip_prefix("---\r\n") {
        r
    } else {
        return src;
    };
    let mut offset = 0;
    for line in rest.split_inclusive('\n') {
        let trimmed = line.trim_end_matches(['\r', '\n']);
        offset += line.len();
        if trimmed == "---" || trimmed == "..." {
            return &rest[offset..];
        }
    }
    src
}

// ---- document read / write --------------------------------------------------

/// Read a full Branchwork document (one or more sheets, plus metadata) from
/// Markdown. Any standard Markdown file without Branchwork comments loads as a
/// single sheet with default styling.
pub fn read_document(src: &str, fallback_title: &str) -> Document {
    let src = strip_frontmatter(src.trim_start_matches('\u{feff}'));

    let mut sections: Vec<(SheetMeta, String)> = Vec::new();
    let mut cur_meta = SheetMeta::default();
    let mut cur_body = String::new();
    let mut in_fence = false;
    let mut fence_char = '`';

    for line in src.split_inclusive('\n') {
        let trimmed = line.trim();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            let ch = trimmed.chars().next().unwrap();
            if !in_fence {
                in_fence = true;
                fence_char = ch;
            } else if ch == fence_char {
                in_fence = false;
            }
            cur_body.push_str(line);
            continue;
        }
        if !in_fence {
            if let Some(meta_opt) = parse_comment_json::<SheetMeta>(trimmed, MULTI_SHEET_PREFIX) {
                if !sections.is_empty() || !cur_body.trim().is_empty() || !cur_meta.is_empty() {
                    sections.push((std::mem::take(&mut cur_meta), std::mem::take(&mut cur_body)));
                }
                cur_meta = meta_opt.unwrap_or_default();
                continue;
            }
            if cur_body.trim().is_empty() && cur_meta.is_empty() {
                if let Some(Some(meta)) = parse_comment_json::<SheetMeta>(trimmed, SHEET_PREFIX) {
                    cur_meta = meta;
                    continue;
                }
            }
        }
        cur_body.push_str(line);
    }
    if sections.is_empty() || !cur_body.trim().is_empty() || !cur_meta.is_empty() {
        sections.push((cur_meta, cur_body));
    }

    let multi = sections.len() > 1;
    let mut sheets = Vec::with_capacity(sections.len());
    for (i, (meta, body)) in sections.into_iter().enumerate() {
        let fallback = if multi { format!("Sheet {}", i + 1) } else { fallback_title.to_string() };
        let root = import(&body, &fallback);
        let default_title = if root.title.is_empty() { fallback } else { root.title.clone() };
        let mut sheet = Sheet::new(default_title, root);
        meta.apply_to(&mut sheet);
        sheets.push(sheet);
    }
    Document { sheets }
}

/// Write a full Branchwork document to Markdown.
pub fn write_document(doc: &Document) -> String {
    let multi = doc.sheets.len() > 1;
    let mut out = String::new();
    for (i, sheet) in doc.sheets.iter().enumerate() {
        let meta = SheetMeta::from_sheet(sheet, multi);
        if i == 0 {
            if !meta.is_empty() {
                let json = serde_json::to_string(&meta).expect("sheet meta serializes");
                out.push_str(&format!("{SHEET_PREFIX} {json} -->\n\n"));
            }
        } else {
            if !out.ends_with('\n') {
                out.push('\n');
            }
            out.push('\n');
            if meta.is_empty() {
                out.push_str(&format!("{MULTI_SHEET_PREFIX} -->\n\n"));
            } else {
                let json = serde_json::to_string(&meta).expect("sheet meta serializes");
                out.push_str(&format!("{MULTI_SHEET_PREFIX} {json} -->\n\n"));
            }
        }
        out.push_str(&export(&sheet.root));
    }
    out.trim_end().to_string() + "\n"
}

// ---- link helpers -----------------------------------------------------------

/// A link extracted from a topic's title or notes (Obsidian `[[wikilink]]` or
/// standard Markdown `[label](target)`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedLink {
    pub label: String,
    pub target: String,
}

/// Default display label Obsidian shows for a wikilink's inner target
/// (`"folder/Project Plan"` -> `"Project Plan"`, `"#Goals"` -> `"Goals"`).
pub fn wikilink_default_display(inner: &str) -> String {
    let inner = inner.trim();
    if let Some(h) = inner.strip_prefix('#') {
        return h.trim().to_string();
    }
    let last = inner.rsplit('/').next().unwrap_or(inner);
    last.strip_suffix(".md")
        .or_else(|| last.strip_suffix(".MD"))
        .unwrap_or(last)
        .to_string()
}

/// Parses the body inside `[[...]]` into `(display_label, "[[target]]")`.
pub(crate) fn parse_wikilink_inner(inner: &str) -> Option<ParsedLink> {
    if inner.is_empty() || inner.contains('\n') || inner.contains("[[") || inner.contains("]]") {
        return None;
    }
    let (raw_target, alias) = match inner.split_once('|') {
        Some((t, a)) => (t.trim(), Some(a.trim())),
        None => (inner.trim(), None),
    };
    if raw_target.is_empty() {
        return None;
    }
    let label = match alias {
        Some(a) if !a.is_empty() => a.to_string(),
        _ => wikilink_default_display(raw_target),
    };
    Some(ParsedLink { label, target: format!("[[{raw_target}]]") })
}

/// If `text[i..]` starts with a wikilink (`[[...]]`) or Markdown link
/// (`[label](dest)`), returns `(end_byte_index, ParsedLink)`.
pub(crate) fn scan_link_at(text: &str, i: usize) -> Option<(usize, ParsedLink)> {
    let bytes = text.as_bytes();
    if bytes.get(i) != Some(&b'[') {
        return None;
    }
    if bytes.get(i + 1) == Some(&b'[') {
        let rel_end = text[i + 2..].find("]]")?;
        let parsed = parse_wikilink_inner(&text[i + 2..i + 2 + rel_end])?;
        return Some((i + 2 + rel_end + 2, parsed));
    }
    let close_br = text[i + 1..].find(']')?;
    let label_end = i + 1 + close_br;
    if bytes.get(label_end + 1) != Some(&b'(') {
        return None;
    }
    let close_par = text[label_end + 2..].find(')')?;
    let label = &text[i + 1..label_end];
    let dest = text[label_end + 2..label_end + 2 + close_par].trim();
    if dest.is_empty() || label.contains('\n') || dest.contains('\n') {
        return None;
    }
    let label = if label.is_empty() { dest } else { label };
    Some((label_end + 2 + close_par + 1, ParsedLink { label: label.to_string(), target: dest.to_string() }))
}

/// If the entire trimmed string is a single Obsidian wikilink (`[[target]]` or
/// `[[target|alias]]`), returns `(display_title, "[[target]]")`.
pub fn parse_whole_wikilink(s: &str) -> Option<(String, String)> {
    let inner = s.trim().strip_prefix("[[")?.strip_suffix("]]")?;
    let p = parse_wikilink_inner(inner)?;
    Some((p.label, p.target))
}

/// Extracts all Obsidian `[[wikilink]]` and Markdown `[label](url)` links from
/// arbitrary text (titles or notes), skipping image embeds (`![...]`).
pub fn extract_inline_links(text: &str) -> Vec<ParsedLink> {
    let mut out = Vec::new();
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\' {
            i += 2;
            continue;
        }
        if let Some((end, link)) = scan_link_at(text, i) {
            if !(i > 0 && bytes[i - 1] == b'!') {
                out.push(link);
            }
            i = end;
            continue;
        }
        i += 1;
    }
    out
}

// ---- single-tree import / export --------------------------------------------

struct Entry {
    depth: usize,
    title: String,
    /// Byte spans `(start, end, dest_url)` of Markdown links inside `title`.
    title_links: Vec<(usize, usize, String)>,
    notes: String,
    meta: Option<TopicMeta>,
}

enum Target {
    None,
    Title(usize),
    Notes(usize),
}

pub fn import(src: &str, fallback_title: &str) -> Topic {
    let src = strip_frontmatter(src.trim_start_matches('\u{feff}'));
    let mut entries: Vec<Entry> = Vec::new();
    let mut target = Target::None;
    let mut heading = 0usize;
    let mut list_depth = 0usize;
    // Stack of (entry_index, saw_first_paragraph_or_sublist) for active list items.
    let mut item_stack: Vec<(usize, bool)> = Vec::new();
    // Active Markdown link in title: (entry_index, byte_start, dest_url).
    let mut active_title_link: Option<(usize, usize, String)> = None;
    // Active Markdown link destination stack inside notes.
    let mut active_note_links: Vec<String> = Vec::new();

    for ev in Parser::new_ext(src, Options::ENABLE_STRIKETHROUGH) {
        match ev {
            Event::Start(Tag::Heading { level, .. }) => {
                let lvl = level as usize;
                entries.push(Entry {
                    depth: lvl,
                    title: String::new(),
                    title_links: Vec::new(),
                    notes: String::new(),
                    meta: None,
                });
                target = Target::Title(entries.len() - 1);
            }
            Event::End(TagEnd::Heading(level)) => {
                heading = level as usize;
                target = Target::None;
            }
            Event::Start(Tag::List(_)) => {
                if let Some((_, saw)) = item_stack.last_mut() {
                    *saw = true;
                }
                list_depth += 1;
                target = Target::None;
            }
            Event::End(TagEnd::List(_)) => {
                list_depth = list_depth.saturating_sub(1);
                target = Target::None;
            }
            Event::Start(Tag::Item) => {
                let idx = entries.len();
                entries.push(Entry {
                    depth: heading + list_depth,
                    title: String::new(),
                    title_links: Vec::new(),
                    notes: String::new(),
                    meta: None,
                });
                item_stack.push((idx, false));
                target = Target::Title(idx);
            }
            Event::End(TagEnd::Item) => {
                item_stack.pop();
                target = Target::None;
            }
            Event::Start(Tag::Paragraph) => {
                if list_depth == 0 {
                    if let Some(i) = entries.len().checked_sub(1) {
                        if !entries[i].notes.is_empty() {
                            entries[i].notes.push_str("\n\n");
                        }
                        target = Target::Notes(i);
                    }
                } else if let Some(&(idx, saw)) = item_stack.last() {
                    if !saw {
                        target = Target::Title(idx);
                    } else {
                        if !entries[idx].notes.is_empty() {
                            entries[idx].notes.push_str("\n\n");
                        }
                        target = Target::Notes(idx);
                    }
                }
            }
            Event::End(TagEnd::Paragraph) => {
                if list_depth > 0 {
                    if let Some((_, saw)) = item_stack.last_mut() {
                        *saw = true;
                    }
                }
                target = Target::None;
            }
            Event::Start(Tag::Link { dest_url, .. }) => match target {
                Target::Title(i) => {
                    let start = entries[i].title.len();
                    active_title_link = Some((i, start, dest_url.to_string()));
                }
                Target::Notes(i) => {
                    entries[i].notes.push('[');
                    active_note_links.push(dest_url.to_string());
                }
                Target::None => {}
            },
            Event::End(TagEnd::Link) => match target {
                Target::Title(i) => {
                    if let Some((idx, start, dest)) = active_title_link.take() {
                        if idx == i {
                            let end = entries[i].title.len();
                            entries[i].title_links.push((start, end, dest));
                        }
                    }
                }
                Target::Notes(i) => {
                    if let Some(dest) = active_note_links.pop() {
                        entries[i].notes.push_str(&format!("]({dest})"));
                    }
                }
                Target::None => {
                    active_title_link = None;
                    active_note_links.pop();
                }
            },
            Event::Start(Tag::Strong) | Event::End(TagEnd::Strong) => match target {
                Target::Title(i) => entries[i].title.push_str("**"),
                Target::Notes(i) => entries[i].notes.push_str("**"),
                Target::None => {}
            },
            Event::Start(Tag::Emphasis) | Event::End(TagEnd::Emphasis) => match target {
                Target::Title(i) => entries[i].title.push('*'),
                Target::Notes(i) => entries[i].notes.push('*'),
                Target::None => {}
            },
            Event::Start(Tag::Strikethrough) | Event::End(TagEnd::Strikethrough) => match target {
                Target::Title(i) => entries[i].title.push_str("~~"),
                Target::Notes(i) => entries[i].notes.push_str("~~"),
                Target::None => {}
            },
            Event::Code(t) => match target {
                Target::Title(i) => {
                    entries[i].title.push('`');
                    entries[i].title.push_str(&t);
                    entries[i].title.push('`');
                }
                Target::Notes(i) => {
                    entries[i].notes.push('`');
                    entries[i].notes.push_str(&t);
                    entries[i].notes.push('`');
                }
                Target::None => {}
            },
            Event::Text(t) => match target {
                Target::Title(i) => entries[i].title.push_str(&t),
                Target::Notes(i) => entries[i].notes.push_str(&t),
                Target::None => {}
            },
            Event::InlineHtml(h) | Event::Html(h) => {
                let trimmed = h.trim();
                if trimmed.eq_ignore_ascii_case("<u>") || trimmed.eq_ignore_ascii_case("</u>") {
                    match target {
                        Target::Title(i) => entries[i].title.push_str(trimmed),
                        Target::Notes(i) => entries[i].notes.push_str(trimmed),
                        Target::None => {}
                    }
                } else if let Target::Title(i) = target {
                    if let Some(meta) = parse_topic_meta(&h) {
                        entries[i].meta = Some(meta);
                    }
                }
            }
            Event::SoftBreak | Event::HardBreak => match target {
                Target::Title(i) => entries[i].title.push(' '),
                Target::Notes(i) => entries[i].notes.push('\n'),
                Target::None => {}
            },
            _ => {}
        }
    }

    // Build the tree from (depth, topic) pairs.
    let mut roots: Vec<Topic> = Vec::new();
    let mut stack: Vec<(usize, Topic)> = Vec::new();
    fn pop_into(stack: &mut Vec<(usize, Topic)>, roots: &mut Vec<Topic>) {
        let (_, t) = stack.pop().unwrap();
        match stack.last_mut() {
            Some((_, p)) => p.children.push(t),
            None => roots.push(t),
        }
    }
    for e in entries {
        let trimmed = e.title.trim();
        let lead = e.title.len() - e.title.trim_start().len();
        let trail_end = lead + trimmed.len();

        let (title, link) = if e.title_links.len() == 1
            && e.title_links[0].0 <= lead
            && e.title_links[0].1 >= trail_end
            && !e.title_links[0].2.is_empty()
        {
            (trimmed.to_string(), Some(e.title_links[0].2.clone()))
        } else if !e.title_links.is_empty() {
            // Reconstruct inline Markdown links inside a longer title so URLs survive.
            let mut rebuilt = String::new();
            let mut cursor = 0;
            for (start, end, dest) in &e.title_links {
                if *start >= cursor && *end <= e.title.len() {
                    rebuilt.push_str(&e.title[cursor..*start]);
                    rebuilt.push('[');
                    rebuilt.push_str(&e.title[*start..*end]);
                    rebuilt.push_str("](");
                    rebuilt.push_str(dest);
                    rebuilt.push(')');
                    cursor = *end;
                }
            }
            rebuilt.push_str(&e.title[cursor..]);
            (rebuilt.trim().to_string(), None)
        } else if let Some((display, wl)) = parse_whole_wikilink(trimmed) {
            (display, Some(wl))
        } else {
            (trimmed.to_string(), None)
        };

        let mut t = Topic::new(title);
        t.link = link;
        let notes = e.notes.trim();
        if !notes.is_empty() {
            t.notes = Some(notes.to_string());
        }
        if let Some(meta) = e.meta {
            meta.apply_to(&mut t);
        }
        while stack.last().is_some_and(|(d, _)| *d >= e.depth) {
            pop_into(&mut stack, &mut roots);
        }
        stack.push((e.depth, t));
    }
    while !stack.is_empty() {
        pop_into(&mut stack, &mut roots);
    }
    if roots.is_empty() {
        return Topic::new(fallback_title);
    }
    wrap_roots(roots, fallback_title)
}

/// True if pasted text should be read as Markdown rather than indented text:
/// it has an ATX heading (`#` to `######` followed by a space).
pub fn looks_like_markdown(src: &str) -> bool {
    src.lines().any(|l| {
        let l = l.trim_start();
        let hashes = l.chars().take_while(|c| *c == '#').count();
        (1..=6).contains(&hashes) && l[hashes..].starts_with([' ', '\t'])
    })
}

fn escape_md_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if matches!(c, '\\' | '`' | '*' | '_' | '[' | ']' | '<' | '>' | '#' | '|' | '~') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// Preserves intact inline formatting spans (`[[links]]`, `[label](url)`,
/// `***...***`, `**...**`, `*...*`, `~~...~~`, `==...==`, `` `...` ``,
/// `<u>...</u>`) while escaping stray Markdown punctuation.
fn one_line_inline(s: &str, out: &mut String) {
    let bytes = s.as_bytes();
    let mut i = 0;
    let mut plain_start = 0;

    while i < bytes.len() {
        // Keep intact wikilinks and Markdown links verbatim.
        if bytes[i] == b'[' {
            if let Some((end, _)) = scan_link_at(s, i) {
                out.push_str(&escape_md_text(&s[plain_start..i]));
                out.push_str(&s[i..end]);
                i = end;
                plain_start = i;
                continue;
            }
        }
        // Keep exact `<u>...</u>` spans.
        if s[i..].starts_with("<u>") {
            if let Some(rel_end) = s[i + 3..].find("</u>") {
                let inner_end = i + 3 + rel_end;
                out.push_str(&escape_md_text(&s[plain_start..i]));
                out.push_str("<u>");
                one_line_inline(&s[i + 3..inner_end], out);
                out.push_str("</u>");
                i = inner_end + 4;
                plain_start = i;
                continue;
            }
        }
        // Keep inline code verbatim.
        if bytes[i] == b'`' {
            if let Some(rel_end) = s[i + 1..].find('`') {
                let end = i + 1 + rel_end + 1;
                out.push_str(&escape_md_text(&s[plain_start..i]));
                out.push_str(&s[i..end]);
                i = end;
                plain_start = i;
                continue;
            }
        }
        // Keep paired symmetric inline delimiters.
        let mut matched = false;
        for delim in ["***", "**", "*", "~~", "=="] {
            if s[i..].starts_with(delim) {
                let inner_start = i + delim.len();
                let valid_open = s[inner_start..]
                    .chars()
                    .next()
                    .is_some_and(|c| !c.is_whitespace() && !(delim.starts_with('*') && c == '*'));
                if valid_open {
                    if let Some(inner_end) = crate::richtext::find_closing_delim(s, inner_start, delim, true) {
                        if inner_end > inner_start {
                            out.push_str(&escape_md_text(&s[plain_start..i]));
                            out.push_str(delim);
                            one_line_inline(&s[inner_start..inner_end], out);
                            out.push_str(delim);
                            i = inner_end + delim.len();
                            plain_start = i;
                            matched = true;
                            break;
                        }
                    }
                }
            }
        }
        if matched {
            continue;
        }
        if let Some(ch) = s[i..].chars().next() {
            i += ch.len_utf8();
        } else {
            break;
        }
    }
    out.push_str(&escape_md_text(&s[plain_start..]));
}

/// One line of Markdown-safe text, preserving intact `[[wikilinks]]`,
/// `[label](url)`, and inline rich-text formatting spans so they survive
/// save/reload.
fn one_line(s: &str) -> String {
    let joined = s.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out = String::with_capacity(joined.len());
    one_line_inline(&joined, &mut out);
    out
}

/// Formats a topic's title (plus its explicit `link`, if any) as native
/// Obsidian/Markdown text so links show up in Obsidian's Graph View & Backlinks.
fn format_title(t: &Topic) -> String {
    let Some(link) = t.link.as_deref().map(str::trim).filter(|s| !s.is_empty()) else {
        return one_line(&t.title);
    };
    let clean_title = t.title.split_whitespace().collect::<Vec<_>>().join(" ");
    if let Some(inner) = link.strip_prefix("[[").and_then(|s| s.strip_suffix("]]")) {
        let inner = inner.trim();
        let default_disp = wikilink_default_display(inner);
        if clean_title.is_empty() || clean_title == default_disp {
            format!("[[{inner}]]")
        } else {
            let alias = clean_title.replace('|', " ");
            format!("[[{inner}|{alias}]]")
        }
    } else {
        let label = if clean_title.is_empty() { link.to_string() } else { one_line(&clean_title) };
        format!("[{label}]({link})")
    }
}

fn meta_suffix(t: &Topic) -> String {
    let meta = TopicMeta::from_topic(t);
    if meta.is_empty() {
        String::new()
    } else {
        let json = serde_json::to_string(&meta).expect("topic meta serializes");
        format!(" {TOPIC_PREFIX}{json} -->")
    }
}

pub fn export(root: &Topic) -> String {
    fn go(t: &Topic, depth: usize, out: &mut String) {
        let suffix = meta_suffix(t);
        let title = format_title(t);
        if depth <= 2 {
            out.push_str(&format!("{} {title}{suffix}\n\n", "#".repeat(depth + 1)));
            if let Some(n) = &t.notes {
                let n = n.trim();
                if !n.is_empty() {
                    out.push_str(n);
                    out.push_str("\n\n");
                }
            }
        } else {
            let indent = "  ".repeat(depth - 3);
            out.push_str(&format!("{indent}- {title}{suffix}\n"));
            if let Some(n) = &t.notes {
                let n = n.trim();
                if !n.is_empty() {
                    out.push('\n');
                    let note_indent = format!("{indent}  ");
                    for line in n.lines() {
                        if line.trim().is_empty() {
                            out.push('\n');
                        } else {
                            out.push_str(&note_indent);
                            out.push_str(line);
                            out.push('\n');
                        }
                    }
                    out.push('\n');
                }
            }
        }
        for c in &t.children {
            go(c, depth + 1, out);
        }
        if depth == 2 && !t.children.is_empty() && !out.ends_with("\n\n") {
            out.push('\n');
        }
    }
    let mut out = String::new();
    go(root, 0, &mut out);
    out.trim_end().to_string() + "\n"
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::io::test_util::sample;

    #[test]
    fn roundtrip() {
        let mut deep = sample();
        deep.children[0].children[0].children[0].notes = Some("Deep note line 1\n\nDeep note para 2".into());
        deep.children[0].children[0].children[0].children = vec![Topic::new("Fourth level")];
        let md = export(&deep);
        let back = import(&md, "x");
        assert_eq!(back.shape(), deep.shape());
        assert_eq!(back.children[0].notes.as_deref(), Some("Line one\nLine two"));
        assert_eq!(back.children[0].labels, vec!["urgent", "q3"]);
        assert!(back.children[0].children[0].collapsed);
        assert_eq!(
            back.children[0].children[0].children[0].notes.as_deref(),
            Some("Deep note line 1\n\nDeep note para 2")
        );
    }

    #[test]
    fn deep_bullet_with_notes_style_children_and_styled_sibling() {
        let mut d1 = Topic::new("Deep one");
        d1.notes = Some("Note on deep item".into());
        d1.labels = vec!["prio".into()];
        d1.style.fill = Some(Color::rgb(0xaa, 0xbb, 0xcc));
        d1.children = vec![Topic::new("Nested child")];

        let mut d2 = Topic::new("Deep two");
        d2.style.bold = Some(true);
        d2.collapsed = true;

        let root = Topic::new("Root").with_children(vec![Topic::new("Branch")
            .with_children(vec![Topic::new("Sub").with_children(vec![d1, d2])])]);

        let md = export(&root);
        let back = import(&md, "x");
        assert_eq!(back.shape(), root.shape());
        let b_d1 = &back.children[0].children[0].children[0];
        let b_d2 = &back.children[0].children[0].children[1];
        assert_eq!(b_d1.notes.as_deref(), Some("Note on deep item"));
        assert_eq!(b_d1.labels, vec!["prio"]);
        assert_eq!(b_d1.style.fill, Some(Color::rgb(0xaa, 0xbb, 0xcc)));
        assert_eq!(b_d1.children.len(), 1);
        assert_eq!(b_d1.children[0].title, "Nested child");
        assert_eq!(b_d2.style.bold, Some(true));
        assert!(b_d2.collapsed);
    }

    #[test]
    fn plain_document_has_no_metadata_comments() {
        let doc = Document::from_root(
            Topic::new("Garden Plan").with_children(vec![
                Topic::new("Vegetables").with_children(vec![Topic::new("Tomatoes")]),
                Topic::new("Tools"),
            ]),
        );
        let md = write_document(&doc);
        assert!(!md.contains("<!--"), "plain map should have no comments:\n{md}");
        let back = read_document(&md, "garden");
        assert_eq!(back.sheets.len(), 1);
        assert_eq!(back.sheets[0].title, "Garden Plan");
        assert_eq!(back.sheets[0].root.shape(), doc.sheets[0].root.shape());
        // Saving again after reopening still emits zero comments.
        let md2 = write_document(&back);
        assert_eq!(md2, md);
    }

    #[test]
    fn full_fidelity_document_roundtrip() {
        let mut root1 = sample();
        root1.style.fill = Some(Color::rgb(0x11, 0x22, 0x33));
        root1.style.shape = Some(BubbleShape::Capsule);
        root1.style.bold = Some(true);
        root1.children[0].style.line_color = Some(Color::rgb(0xe0, 0x7a, 0x5f));
        root1.children[0].children[0].children[0].style.italic = Some(true);
        root1.children[0].children[0].children[0].labels = vec!["deep".into()];

        let mut s1 = Sheet::new("Roadmap", root1);
        s1.layout = LayoutKind::Tree;
        s1.theme = "Midnight".into();
        s1.edge_style = EdgeStyle::Elbow;

        let mut s2 = Sheet::new("Backlog", Topic::new("Backlog").with_children(vec![Topic::new("Item A")]));
        s2.layout = LayoutKind::TimelineAcross;
        s2.theme = "Paper".into();

        let doc = Document { sheets: vec![s1, s2] };
        let md = write_document(&doc);
        let back = read_document(&md, "fallback");

        assert_eq!(back.sheets.len(), 2);
        assert_eq!(back.sheets[0].title, "Roadmap");
        assert_eq!(back.sheets[0].layout, LayoutKind::Tree);
        assert_eq!(back.sheets[0].theme, "Midnight");
        assert_eq!(back.sheets[0].edge_style, EdgeStyle::Elbow);
        assert_eq!(back.sheets[0].root.shape(), doc.sheets[0].root.shape());
        assert_eq!(back.sheets[0].root.style, doc.sheets[0].root.style);
        assert_eq!(back.sheets[0].root.children[0].style, doc.sheets[0].root.children[0].style);
        assert_eq!(back.sheets[0].root.children[0].labels, doc.sheets[0].root.children[0].labels);
        assert_eq!(
            back.sheets[0].root.children[0].children[0].collapsed,
            doc.sheets[0].root.children[0].children[0].collapsed
        );
        assert_eq!(
            back.sheets[0].root.children[0].children[0].children[0].style,
            doc.sheets[0].root.children[0].children[0].children[0].style
        );
        assert_eq!(
            back.sheets[0].root.children[0].children[0].children[0].labels,
            doc.sheets[0].root.children[0].children[0].children[0].labels
        );

        assert_eq!(back.sheets[1].title, "Backlog");
        assert_eq!(back.sheets[1].layout, LayoutKind::TimelineAcross);
        assert_eq!(back.sheets[1].theme, "Paper");
        assert_eq!(back.sheets[1].root.shape(), doc.sheets[1].root.shape());
    }

    #[test]
    fn skips_yaml_frontmatter() {
        let src = "---\ntags: [work, plan]\n---\n\n# Plan\n\n## Alpha\n- One\n";
        let doc = read_document(src, "fallback");
        assert_eq!(doc.sheets[0].root.shape(), "Plan\n  Alpha\n    One\n");
    }

    #[test]
    fn detects_markdown() {
        assert!(looks_like_markdown("# Garden\n\n## Veg\n- Tomatoes\n"));
        assert!(looks_like_markdown("intro\n  ## Branch\n"));
        assert!(!looks_like_markdown("Root\n\tChild\n  - bullet\n"));
        assert!(!looks_like_markdown("#hashtag\n####### seven\n"));
    }

    #[test]
    fn skill_format() {
        let src = "# Garden Plan\n\n## Vegetables\nSpring planting only.\n- Tomatoes\n  - Cherry\n  - Roma\n- Lettuce\n\n## Tools\n- Hoe\n- Watering can\n";
        let t = import(src, "x");
        assert_eq!(
            t.shape(),
            "Garden Plan\n  Vegetables\n    Tomatoes\n      Cherry\n      Roma\n    Lettuce\n  Tools\n    Hoe\n    Watering can\n"
        );
        assert_eq!(t.children[0].notes.as_deref(), Some("Spring planting only."));
    }

    #[test]
    fn plain_list_and_multiple_headings() {
        let t = import("- a\n  - b\n- c\n", "Doc");
        assert_eq!(t.shape(), "Doc\n  a\n    b\n  c\n");
        let t = import("# One\n## Two\n# Three\n", "Doc");
        assert_eq!(t.shape(), "Doc\n  One\n    Two\n  Three\n");
        let t = import("# Root\n\nIntro text.\n\n- x\n- y\n", "Doc");
        assert_eq!(t.shape(), "Root\n  x\n  y\n");
        assert_eq!(t.notes.as_deref(), Some("Intro text."));
    }

    #[test]
    fn wikilinks_and_markdown_links_roundtrip() {
        let src = "# Hub\n\n## [[Architecture]]\n\n### [[sub/Project Plan|Roadmap]]\n\n- [Docs](https://example.com)\n- See [[Inline Map]] for details\n\nNotes linking to [[Other Note]] and [Guide](guide.md).\n";
        let doc = read_document(src, "Hub");
        let root = &doc.sheets[0].root;
        assert_eq!(root.children[0].title, "Architecture");
        assert_eq!(root.children[0].link.as_deref(), Some("[[Architecture]]"));
        let roadmap = &root.children[0].children[0];
        assert_eq!(roadmap.title, "Roadmap");
        assert_eq!(roadmap.link.as_deref(), Some("[[sub/Project Plan]]"));
        let docs = &roadmap.children[0];
        assert_eq!(docs.title, "Docs");
        assert_eq!(docs.link.as_deref(), Some("https://example.com"));
        let inline = &roadmap.children[1];
        assert_eq!(inline.title, "See [[Inline Map]] for details");
        assert_eq!(inline.effective_link().as_deref(), Some("[[Inline Map]]"));
        assert!(inline.notes.as_deref().unwrap().contains("[Guide](guide.md)"));
        assert!(inline.notes.as_deref().unwrap().contains("[[Other Note]]"));

        // Exporting produces clean Obsidian-native Markdown with zero metadata comments.
        let md = write_document(&doc);
        assert!(!md.contains("<!--"), "linked map should stay pure Markdown:\n{md}");
        assert!(md.contains("## [[Architecture]]"), "got:\n{md}");
        assert!(md.contains("### [[sub/Project Plan|Roadmap]]"), "got:\n{md}");
        assert!(md.contains("- [Docs](https://example.com)"), "got:\n{md}");
        assert!(md.contains("- See [[Inline Map]] for details"), "got:\n{md}");

        // Re-importing produces identical structure and links.
        let back = read_document(&md, "Hub");
        assert_eq!(back.sheets[0].root.children[0].link, root.children[0].link);
        assert_eq!(back.sheets[0].root.children[0].children[0].link, roadmap.link);
        assert_eq!(back.sheets[0].root.children[0].children[0].children[0].link, docs.link);
    }

    #[test]
    fn extract_inline_links_finds_both_syntaxes() {
        let links = extract_inline_links("Check [[Alpha]], [[dir/Beta|B]], ![img](pic.png), ![[embed.png]], and [Site](https://rust-lang.org).");
        assert_eq!(
            links,
            vec![
                ParsedLink { label: "Alpha".into(), target: "[[Alpha]]".into() },
                ParsedLink { label: "B".into(), target: "[[dir/Beta]]".into() },
                ParsedLink { label: "Site".into(), target: "https://rust-lang.org".into() },
            ]
        );
    }

    #[test]
    fn rich_inline_and_new_style_fields_roundtrip() {
        let mut rich = Topic::new("**Bold**, *italic*, ~~strike~~, `code`, <u>under</u>, ==mark==, and [[Ref]]");
        rich.style.underline = Some(true);
        rich.style.strikethrough = Some(true);
        rich.style.text_align = Some(TextAlign::Left);
        rich.style.max_width = Some(210.0);
        rich.notes = Some("Note with **bold**, *em*, ~~del~~, `fn()`, <u>line</u>, and ==hi==.".into());

        let mut plain_angles = Topic::new("Central & <topic> and A * B");
        plain_angles.style.text_align = Some(TextAlign::Right);

        let root = Topic::new("Root").with_children(vec![rich, plain_angles]);
        let doc = Document::from_root(root);
        let md = write_document(&doc);

        assert!(md.contains("**Bold**"), "got:\n{md}");
        assert!(md.contains("*italic*"), "got:\n{md}");
        assert!(md.contains("~~strike~~"), "got:\n{md}");
        assert!(md.contains("`code`"), "got:\n{md}");
        assert!(md.contains("<u>under</u>"), "got:\n{md}");
        assert!(md.contains("==mark=="), "got:\n{md}");
        assert!(md.contains("[[Ref]]"), "got:\n{md}");

        let back = read_document(&md, "Root");
        let b_rich = &back.sheets[0].root.children[0];
        assert_eq!(b_rich.title, doc.sheets[0].root.children[0].title);
        assert_eq!(b_rich.notes, doc.sheets[0].root.children[0].notes);
        assert_eq!(b_rich.style, doc.sheets[0].root.children[0].style);

        let b_plain = &back.sheets[0].root.children[1];
        assert_eq!(b_plain.title, "Central & <topic> and A * B");
        assert_eq!(b_plain.style.text_align, Some(TextAlign::Right));
    }
}
