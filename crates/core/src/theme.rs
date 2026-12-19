//! Built-in themes. All palettes are Branchwork's own.

use std::collections::HashMap;

use crate::model::{BubbleShape, Color, Topic, TopicId, TopicStyle};

pub const DEFAULT_THEME: &str = "Matte";

#[derive(Clone, Debug)]
pub struct Theme {
    pub name: &'static str,
    pub background: Color,
    pub root_fill: Color,
    pub root_text: Color,
    /// One colour per main branch, cycled.
    pub branches: &'static [Color],
    /// Main topics are filled with their branch colour; deeper topics use this.
    pub sub_fill: Color,
    pub sub_text: Color,
    pub border_width: f32,
    pub line_width: f32,
    pub font_sizes: [f32; 3],
    pub radius: f32,
    /// Deeper topics draw only an underline instead of a box.
    pub underline_subtopics: bool,
}

const fn c(hex: u32) -> Color {
    Color::rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

pub const THEMES: &[Theme] = &[
    // Near-black, square corners and an amber accent, after Omarchy's Matte Black.
    // First in the list, so it is also the fallback for unknown theme names.
    Theme {
        name: "Matte",
        background: c(0x121212),
        root_fill: c(0xe68e0d),
        root_text: c(0x0d0d0d),
        branches: &[c(0xd35f5f), c(0xffc107), c(0x8a8a8d), c(0xc63d3d), c(0xf59e0b), c(0xbebebe)],
        sub_fill: c(0x1e1e1e),
        sub_text: c(0xbebebe),
        border_width: 2.0,
        line_width: 2.0,
        font_sizes: [22.0, 16.0, 14.0],
        radius: 0.0,
        underline_subtopics: false,
    },
    Theme {
        name: "Paper",
        background: c(0xfbfaf7),
        root_fill: c(0x2d3142),
        root_text: c(0xffffff),
        branches: &[c(0xe07a5f), c(0x3d85c6), c(0x81b29a), c(0xf2a541), c(0x8e6cbf), c(0x4fb3bf)],
        sub_fill: c(0xffffff),
        sub_text: c(0x2d3142),
        border_width: 1.5,
        line_width: 2.0,
        font_sizes: [22.0, 16.0, 14.0],
        radius: 8.0,
        underline_subtopics: false,
    },
    Theme {
        name: "Midnight",
        background: c(0x1b1e2b),
        root_fill: c(0xf5c26b),
        root_text: c(0x1b1e2b),
        branches: &[c(0x7aa2f7), c(0xbb9af7), c(0x9ece6a), c(0xff9e64), c(0x2ac3de), c(0xf7768e)],
        sub_fill: c(0x262a3b),
        sub_text: c(0xdfe3f2),
        border_width: 1.5,
        line_width: 2.0,
        font_sizes: [22.0, 16.0, 14.0],
        radius: 10.0,
        underline_subtopics: false,
    },
    Theme {
        name: "Meadow",
        background: c(0xf3f8f1),
        root_fill: c(0x2f6f4f),
        root_text: c(0xffffff),
        branches: &[c(0x5a9e6f), c(0x9bbf4a), c(0x3e8f8a), c(0xc8a84b), c(0x6d8f3a)],
        sub_fill: c(0xffffff),
        sub_text: c(0x23402f),
        border_width: 1.5,
        line_width: 2.5,
        font_sizes: [22.0, 16.0, 14.0],
        radius: 16.0,
        underline_subtopics: true,
    },
    Theme {
        name: "Ember",
        background: c(0xfff7f0),
        root_fill: c(0xb23a48),
        root_text: c(0xffffff),
        branches: &[c(0xe4572e), c(0xf3a712), c(0xa8201a), c(0xd17a22), c(0x7d4e57)],
        sub_fill: c(0xfffdfb),
        sub_text: c(0x4a2026),
        border_width: 1.5,
        line_width: 2.0,
        font_sizes: [23.0, 16.0, 14.0],
        radius: 4.0,
        underline_subtopics: false,
    },
    Theme {
        name: "Slate",
        background: c(0xffffff),
        root_fill: c(0x222222),
        root_text: c(0xffffff),
        branches: &[c(0x555555), c(0x777777), c(0x444444), c(0x666666)],
        sub_fill: c(0xffffff),
        sub_text: c(0x222222),
        border_width: 1.2,
        line_width: 1.5,
        font_sizes: [21.0, 15.0, 13.0],
        radius: 2.0,
        underline_subtopics: true,
    },
];

pub fn by_name(name: &str) -> &'static Theme {
    THEMES.iter().find(|t| t.name.eq_ignore_ascii_case(name)).unwrap_or(&THEMES[0])
}

/// Final look of one topic after the theme and its own overrides.
#[derive(Clone, Debug, PartialEq)]
pub struct Resolved {
    pub fill: Color,
    pub border: Color,
    pub text: Color,
    pub font_size: f32,
    pub bold: bool,
    pub italic: bool,
    pub branch: Color,
    pub shape: BubbleShape,
    /// Draw only an underline instead of a box (`shape == Underline`).
    pub underline: bool,
}

impl Theme {
    /// `branch_index` is the index of the main branch the topic belongs to.
    /// `style.line_color` should already include any colour inherited from
    /// above (see [`line_colors`]).
    pub fn resolve(&self, style: &TopicStyle, depth: usize, branch_index: usize) -> Resolved {
        let theme_branch = self.branches[branch_index % self.branches.len()];
        let branch = style.line_color.unwrap_or(theme_branch);
        let (fill, border, text, underline) = match depth {
            0 => (self.root_fill, self.root_fill, self.root_text, false),
            1 => {
                let text = if theme_branch.luminance() > 0.6 { c(0x222222) } else { c(0xffffff) };
                (theme_branch, theme_branch, text, false)
            }
            _ => (self.sub_fill, branch, self.sub_text, self.underline_subtopics),
        };
        let has_custom_box = style.fill.is_some() || style.border.is_some();
        let shape = style.shape.unwrap_or(if underline && !has_custom_box {
            BubbleShape::Underline
        } else {
            BubbleShape::Rounded
        });
        Resolved {
            fill: style.fill.unwrap_or(if shape.is_open() { Color::TRANSPARENT } else { fill }),
            border: style.border.unwrap_or(border),
            text: style.text_color.unwrap_or(if shape.is_open() && depth <= 1 { self.sub_text } else { text }),
            font_size: style.font_size.unwrap_or(self.font_sizes[depth.min(2)]),
            bold: style.bold.unwrap_or(depth <= 1),
            italic: style.italic.unwrap_or(false),
            branch,
            shape,
            underline: shape == BubbleShape::Underline,
        }
    }
}

/// Branch line colour of every topic that has one, set on itself or on the
/// nearest topic above it that sets one.
pub fn line_colors(root: &Topic) -> HashMap<TopicId, Color> {
    fn go(t: &Topic, inherited: Option<Color>, out: &mut HashMap<TopicId, Color>) {
        let own = t.style.line_color.or(inherited);
        if let Some(c) = own {
            out.insert(t.id.clone(), c);
        }
        for k in &t.children {
            go(k, own, out);
        }
    }
    let mut out = HashMap::new();
    go(root, None, &mut out);
    out
}

/// A topic's style with its inherited branch line colour filled in.
pub fn effective_style(t: &Topic, lines: &HashMap<TopicId, Color>) -> TopicStyle {
    let mut s = t.style.clone();
    s.line_color = lines.get(&t.id).copied();
    s
}

/// For each topic: (depth, main-branch index). The root's branch index is 0.
pub fn branch_indices(root: &Topic) -> Vec<(String, usize, usize)> {
    let mut out = vec![(root.id.clone(), 0, 0)];
    for (i, c) in root.children.iter().enumerate() {
        c.walk(1, &mut |t, d| out.push((t.id.clone(), d, i)));
    }
    out
}
