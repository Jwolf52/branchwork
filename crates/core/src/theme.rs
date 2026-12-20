//! Built-in and live Omarchy themes.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{OnceLock, RwLock};

use crate::model::{BubbleShape, Color, Topic, TopicId, TopicStyle};

pub const OMARCHY_THEME: &str = "Omarchy";
pub const DEFAULT_THEME: &str = OMARCHY_THEME;

pub const THEME_NAMES: &[&str] = &[OMARCHY_THEME, "Matte", "Paper", "Midnight", "Meadow", "Ember", "Slate"];

#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    pub name: &'static str,
    pub background: Color,
    pub root_fill: Color,
    pub root_text: Color,
    /// One colour per main branch, cycled.
    pub branches: Vec<Color>,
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

/// WCAG relative luminance (0.0 = black, 1.0 = white).
pub fn relative_luminance(col: Color) -> f32 {
    let linear = |v: u8| {
        let s = v as f32 / 255.0;
        if s <= 0.04045 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(col.r) + 0.7152 * linear(col.g) + 0.0722 * linear(col.b)
}

/// Readable dark or light ink for text drawn on top of `bg` (same 0.179 WCAG
/// threshold Omarchy's own apps use for `accentForeground`).
pub fn contrast_ink(bg: Color) -> Color {
    if relative_luminance(bg) > 0.179 {
        c(0x111111)
    } else {
        c(0xffffff)
    }
}

fn color_distance_sq(a: Color, b: Color) -> i32 {
    let dr = a.r as i32 - b.r as i32;
    let dg = a.g as i32 - b.g as i32;
    let db = a.b as i32 - b.b as i32;
    dr * dr + dg * dg + db * db
}

/// Parsed Omarchy desktop palette from `~/.local/state/omarchy/current/theme/colors.toml`
/// plus Hyprland's window corner rounding.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OmarchyPalette {
    pub light: bool,
    pub background: Color,
    pub dark_background: Color,
    pub darker_background: Color,
    pub lighter_background: Color,
    pub foreground: Color,
    pub bright_foreground: Color,
    pub accent: Color,
    pub accent_foreground: Color,
    pub selection: Color,
    pub muted: Color,
    pub red: Color,
    pub orange: Color,
    pub yellow: Color,
    pub green: Color,
    pub cyan: Color,
    pub blue: Color,
    pub magenta: Color,
    pub bright_yellow: Color,
    pub bright_blue: Color,
    pub bright_cyan: Color,
    pub bright_magenta: Color,
    /// Hyprland `decoration:rounding` in pixels (0 when sharp / not on Hyprland).
    pub rounding: u32,
    /// True when loaded from a real Omarchy `colors.toml`.
    pub from_omarchy: bool,
}

impl Default for OmarchyPalette {
    /// Without Omarchy: Matte Black–style dark surface with Omarchy's fallback accent.
    fn default() -> Self {
        let accent = c(0xFFD60A);
        Self {
            light: false,
            background: c(0x121212),
            dark_background: c(0x0e0e10),
            darker_background: c(0x09090b),
            lighter_background: c(0x1e1e22),
            foreground: c(0xe6e6e9),
            bright_foreground: c(0xf5f5f7),
            accent,
            accent_foreground: contrast_ink(accent),
            selection: c(0x3a3a40),
            muted: c(0x5c5c66),
            red: c(0xf7768e),
            orange: c(0xff9e64),
            yellow: c(0xe0af68),
            green: c(0x9ece6a),
            cyan: c(0x7dcfff),
            blue: c(0x7aa2f7),
            magenta: c(0xbb9af7),
            bright_yellow: c(0xe0af68),
            bright_blue: c(0x7aa2f7),
            bright_cyan: c(0x7dcfff),
            bright_magenta: c(0xbb9af7),
            rounding: 0,
            from_omarchy: false,
        }
    }
}

impl OmarchyPalette {
    /// Parses an Omarchy `colors.toml` file, following Omarchy's exact key,
    /// quote, comment, alias, and light/dark resolution rules.
    pub fn parse_colors_toml(src: &str, has_light_mode_file: bool) -> Self {
        let mut raw_colors: HashMap<String, Color> = HashMap::new();
        let mut modes: HashMap<String, String> = HashMap::new();

        for line in src.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((k, rest)) = line.split_once('=') else { continue };
            let key = k.trim().to_ascii_lowercase();
            if key.is_empty() || !key.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_') {
                continue;
            }
            let rest = rest.trim();
            let val = if let Some(q) = rest.strip_prefix('"') {
                let Some((inner, _)) = q.split_once('"') else { continue };
                inner.trim()
            } else if let Some(q) = rest.strip_prefix('\'') {
                let Some((inner, _)) = q.split_once('\'') else { continue };
                inner.trim()
            } else {
                // Bare value, optionally followed by `# trailing comment`.
                // Note: `#rrggbb` itself starts with `#`, so split comment only after the first token.
                rest.split_whitespace().next().unwrap_or("")
            };
            if val.starts_with('#') && val.len() == 7 {
                if let Some(col) = Color::from_hex(val) {
                    raw_colors.insert(key, col);
                }
            } else if val.eq_ignore_ascii_case("light") || val.eq_ignore_ascii_case("dark") {
                modes.insert(key, val.to_ascii_lowercase());
            }
        }

        if raw_colors.is_empty() {
            return Self::default();
        }

        // Older and hand-made themes name some colours differently.
        const ALIASES: &[&[&str]] = &[
            &["background", "bg", "color0"],
            &["foreground", "fg", "color7"],
            &["red", "color1"],
            &["green", "color2"],
            &["yellow", "color3"],
            &["blue", "color4"],
            &["magenta", "color5", "purple"],
            &["cyan", "color6"],
            &["muted", "color8", "dark_foreground"],
            &["selection", "selection_background", "color8", "background"],
            &["orange", "yellow"],
        ];
        for group in ALIASES {
            let primary = group[0];
            if !raw_colors.contains_key(primary) {
                for &alias in &group[1..] {
                    if let Some(&col) = raw_colors.get(alias) {
                        raw_colors.insert(primary.to_string(), col);
                        break;
                    }
                }
            }
        }

        let fb = Self::default();
        let get = |k: &str, default: Color| raw_colors.get(k).copied().unwrap_or(default);

        let background = get("background", fb.background);
        let light = match modes.get("mode").or_else(|| modes.get("theme_type")).map(String::as_str) {
            Some("light") => true,
            Some("dark") => false,
            _ if has_light_mode_file => true,
            _ => (background.r as u32 + background.g as u32 + background.b as u32) > 382,
        };

        let foreground = get("foreground", if light { c(0x1e1e2e) } else { fb.foreground });
        let accent = get("accent", get("blue", fb.accent));
        let dark_background = raw_colors
            .get("dark_background")
            .copied()
            .unwrap_or_else(|| if light { background.shade(-0.04) } else { background.shade(-0.18) });
        let darker_background = raw_colors
            .get("darker_background")
            .copied()
            .unwrap_or_else(|| if light { background.shade(-0.08) } else { background.shade(-0.32) });
        let lighter_background = raw_colors
            .get("lighter_background")
            .copied()
            .unwrap_or_else(|| if light { background.shade(0.35) } else { background.shade(0.08) });
        let bright_foreground = raw_colors.get("bright_foreground").copied().unwrap_or(foreground);
        let selection = get("selection", if light { accent.shade(0.6) } else { fb.selection });
        let muted = raw_colors.get("muted").copied().unwrap_or_else(|| {
            if light {
                foreground.shade(0.35)
            } else {
                foreground.shade(-0.3)
            }
        });
        let red = get("red", fb.red);
        let yellow = get("yellow", fb.yellow);
        let orange = get("orange", yellow);
        let green = get("green", fb.green);
        let cyan = get("cyan", fb.cyan);
        let blue = get("blue", accent);
        let magenta = get("magenta", fb.magenta);
        let bright_yellow = get("bright_yellow", yellow);
        let bright_blue = get("bright_blue", blue);
        let bright_cyan = get("bright_cyan", cyan);
        let bright_magenta = get("bright_magenta", magenta);

        Self {
            light,
            background,
            dark_background,
            darker_background,
            lighter_background,
            foreground,
            bright_foreground,
            accent,
            accent_foreground: contrast_ink(accent),
            selection,
            muted,
            red,
            orange,
            yellow,
            green,
            cyan,
            blue,
            magenta,
            bright_yellow,
            bright_blue,
            bright_cyan,
            bright_magenta,
            rounding: 0,
            from_omarchy: true,
        }
    }

    /// Reads an Omarchy theme from a `colors.toml` path (checking for a sibling `light.mode`).
    pub fn load_from_path(colors_toml: &Path) -> Option<Self> {
        let text = std::fs::read_to_string(colors_toml).ok()?;
        let has_light_mode = colors_toml.parent().is_some_and(|d| d.join("light.mode").exists());
        let p = Self::parse_colors_toml(&text, has_light_mode);
        p.from_omarchy.then_some(p)
    }

    /// Reads the currently active Omarchy theme from standard user paths.
    pub fn load_from_system() -> Self {
        for path in omarchy_colors_candidates() {
            if let Some(p) = Self::load_from_path(&path) {
                return p;
            }
        }
        Self::default()
    }

    /// Converts this Omarchy desktop palette into a mind map [`Theme`].
    pub fn to_map_theme(&self) -> Theme {
        // Choose up to 6 distinct, high-contrast branch colours from the theme palette.
        // Prefer colours that stand apart from both the canvas background and the root accent.
        let prefer_yellow = if color_distance_sq(self.yellow, self.green) < 2500
            && color_distance_sq(self.bright_yellow, self.background) > 4000
        {
            self.bright_yellow
        } else {
            self.yellow
        };
        let pool = [
            self.cyan,
            prefer_yellow,
            self.magenta,
            self.red,
            self.orange,
            self.blue,
            self.green,
            self.bright_blue,
            self.bright_cyan,
            self.bright_magenta,
        ];
        let mut branches: Vec<Color> = Vec::with_capacity(6);
        // First pass: colours distinct from background, root accent, and each other.
        for col in pool {
            if branches.len() == 6 {
                break;
            }
            if color_distance_sq(col, self.background) < 1600 {
                continue;
            }
            if color_distance_sq(col, self.accent) < 900 {
                continue;
            }
            if branches.iter().any(|&b| color_distance_sq(b, col) < 900) {
                continue;
            }
            branches.push(col);
        }
        // Second pass: relax root-accent exclusion if a monochrome theme had few distinct hues.
        if branches.len() < 4 {
            for col in pool.into_iter().chain([self.accent, self.muted, self.foreground]) {
                if branches.len() == 6 {
                    break;
                }
                if color_distance_sq(col, self.background) < 900 {
                    continue;
                }
                if branches.iter().any(|&b| color_distance_sq(b, col) < 400) {
                    continue;
                }
                branches.push(col);
            }
        }
        if branches.is_empty() {
            branches.push(self.accent);
        }

        // Subtopic card fill: subtle elevation over canvas background.
        let sub_fill = if color_distance_sq(self.lighter_background, self.background) >= 64 {
            self.lighter_background
        } else if self.light {
            c(0xffffff)
        } else {
            self.background.shade(0.08)
        };

        Theme {
            name: OMARCHY_THEME,
            background: self.background,
            root_fill: self.accent,
            root_text: self.accent_foreground,
            branches,
            sub_fill,
            sub_text: self.foreground,
            border_width: if self.light { 1.5 } else { 2.0 },
            line_width: 2.0,
            font_sizes: [22.0, 16.0, 14.0],
            radius: (self.rounding as f32).clamp(0.0, 16.0),
            underline_subtopics: false,
        }
    }
}

/// Standard paths where Omarchy writes the active theme's `colors.toml`.
pub fn omarchy_colors_candidates() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(home) = std::env::var_os("HOME") {
        let home = PathBuf::from(home);
        out.push(home.join(".local/state/omarchy/current/theme/colors.toml"));
        out.push(home.join(".config/omarchy/current/theme/colors.toml"));
    }
    out
}

fn omarchy_cache() -> &'static RwLock<Option<(OmarchyPalette, Theme)>> {
    static CACHE: OnceLock<RwLock<Option<(OmarchyPalette, Theme)>>> = OnceLock::new();
    CACHE.get_or_init(|| RwLock::new(None))
}

fn ensure_omarchy_cached() -> (OmarchyPalette, Theme) {
    if let Ok(guard) = omarchy_cache().read() {
        if let Some(pair) = guard.as_ref() {
            return pair.clone();
        }
    }
    let palette = OmarchyPalette::load_from_system();
    let theme = palette.to_map_theme();
    if let Ok(mut guard) = omarchy_cache().write() {
        *guard = Some((palette.clone(), theme.clone()));
    }
    (palette, theme)
}

/// Returns the active cached Omarchy palette, loading from disk on first use.
pub fn omarchy_palette() -> OmarchyPalette {
    ensure_omarchy_cached().0
}

/// Updates the cached Omarchy palette and pre-computed map theme (called by the
/// desktop app's live watcher).
pub fn set_omarchy_palette(palette: OmarchyPalette) {
    let theme = palette.to_map_theme();
    if let Ok(mut guard) = omarchy_cache().write() {
        *guard = Some((palette, theme));
    }
}

fn builtin_themes() -> &'static [Theme] {
    static THEMES: OnceLock<Vec<Theme>> = OnceLock::new();
    THEMES.get_or_init(|| {
        vec![
            // Near-black, square corners and an amber accent, after Omarchy's Matte Black.
            Theme {
                name: "Matte",
                background: c(0x121212),
                root_fill: c(0xe68e0d),
                root_text: c(0x0d0d0d),
                branches: vec![c(0xd35f5f), c(0xffc107), c(0x8a8a8d), c(0xc63d3d), c(0xf59e0b), c(0xbebebe)],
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
                branches: vec![c(0xe07a5f), c(0x3d85c6), c(0x81b29a), c(0xf2a541), c(0x8e6cbf), c(0x4fb3bf)],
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
                branches: vec![c(0x7aa2f7), c(0xbb9af7), c(0x9ece6a), c(0xff9e64), c(0x2ac3de), c(0xf7768e)],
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
                branches: vec![c(0x5a9e6f), c(0x9bbf4a), c(0x3e8f8a), c(0xc8a84b), c(0x6d8f3a)],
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
                branches: vec![c(0xe4572e), c(0xf3a712), c(0xa8201a), c(0xd17a22), c(0x7d4e57)],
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
                branches: vec![c(0x555555), c(0x777777), c(0x444444), c(0x666666)],
                sub_fill: c(0xffffff),
                sub_text: c(0x222222),
                border_width: 1.2,
                line_width: 1.5,
                font_sizes: [21.0, 15.0, 13.0],
                radius: 2.0,
                underline_subtopics: true,
            },
        ]
    })
}

/// Display label for a theme name in UI pickers.
pub fn display_label(name: &str) -> &str {
    if name.eq_ignore_ascii_case(OMARCHY_THEME) {
        "Omarchy (live)"
    } else {
        name
    }
}

/// Returns the resolved [`Theme`] for `name`. Unknown names fall back to the
/// live Omarchy theme (matching `DEFAULT_THEME`).
pub fn by_name(name: &str) -> Theme {
    if name.eq_ignore_ascii_case(OMARCHY_THEME) {
        return ensure_omarchy_cached().1;
    }
    builtin_themes()
        .iter()
        .find(|t| t.name.eq_ignore_ascii_case(name))
        .cloned()
        .unwrap_or_else(|| ensure_omarchy_cached().1)
}

/// Canonical spelling of a theme name, if valid.
pub fn canonical_name(name: &str) -> Option<&'static str> {
    THEME_NAMES.iter().copied().find(|t| t.eq_ignore_ascii_case(name))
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
                let text = contrast_ink(theme_branch);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_dark_omarchy_theme() {
        let src = r##"
mode = "dark"
accent = "#509475" # jade
background = "#111c18"
lighter_background = '#23372B'
foreground = #C1C497
red = "#FF5345"
yellow = "#459451"
bright_yellow = "#E5C736"
orange = "#a2734b"
green = "#549e6a"
cyan = "#2DD5B7"
blue = "#509475"
magenta = "#D2689C"
"##;
        let p = OmarchyPalette::parse_colors_toml(src, false);
        assert!(p.from_omarchy);
        assert!(!p.light);
        assert_eq!(p.background, c(0x111c18));
        assert_eq!(p.accent, c(0x509475));
        assert_eq!(p.foreground, c(0xC1C497));
        assert_eq!(p.lighter_background, c(0x23372B));
        let th = p.to_map_theme();
        assert_eq!(th.name, "Omarchy");
        assert_eq!(th.background, c(0x111c18));
        assert_eq!(th.root_fill, c(0x509475));
        assert_eq!(th.sub_fill, c(0x23372B));
        assert_eq!(th.sub_text, c(0xC1C497));
        assert!(th.branches.len() >= 4);
        // Should prefer bright_yellow (#E5C736) because yellow collides with green.
        assert!(th.branches.contains(&c(0xE5C736)));
    }

    #[test]
    fn parses_light_theme_and_aliases() {
        let src = r##"
bg = "#dfe4c4"
fg = "#1c2d28"
accent = "#5e81ac"
color1 = "#b14752"
color2 = "#556753"
color3 = "#dc8164"
color4 = "#4c6c94"
color5 = "#8a5b81"
color6 = "#3d727d"
"##;
        let p = OmarchyPalette::parse_colors_toml(src, false);
        assert!(p.from_omarchy);
        assert!(p.light, "light background should infer light mode");
        assert_eq!(p.background, c(0xdfe4c4));
        assert_eq!(p.foreground, c(0x1c2d28));
        assert_eq!(p.red, c(0xb14752));
        assert_eq!(p.orange, c(0xdc8164));

        // Explicit light.mode file also triggers light mode even on mid-tone bg.
        let p2 = OmarchyPalette::parse_colors_toml("background = \"#555555\"\naccent = \"#FFD60A\"\n", true);
        assert!(p2.light);
        // High-luminance yellow accent gets dark text.
        assert_eq!(p2.accent_foreground, c(0x111111));
    }

    #[test]
    fn live_cache_updates_omarchy_theme() {
        set_omarchy_palette(OmarchyPalette {
            background: c(0x04222b),
            accent: c(0x17e0c8),
            rounding: 8,
            ..Default::default()
        });
        let th = by_name("Omarchy");
        assert_eq!(th.background, c(0x04222b));
        assert_eq!(th.root_fill, c(0x17e0c8));
        assert_eq!(th.radius, 8.0);
        // Built-in themes still work.
        assert_eq!(by_name("Paper").background, c(0xfbfaf7));
    }
}
