//! Built-in and live Omarchy themes.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{OnceLock, RwLock};

use crate::model::{BubbleShape, Color, TextAlign, Topic, TopicId, TopicStyle};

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
            radius: (self.rounding as f32).clamp(8.0, 16.0),
            underline_subtopics: false,
        }
    }

    /// Renders the "Clean Fork" Branchwork app icon SVG styled from this palette.
    pub fn app_icon_svg(&self) -> String {
        let th = self.to_map_theme();
        let bg = self.background;
        let surface = if color_distance_sq(self.lighter_background, bg) >= 64 {
            self.lighter_background
        } else if self.light {
            bg.shade(-0.06)
        } else {
            bg.shade(0.10)
        };
        let border = if color_distance_sq(self.muted, surface) >= 64 {
            self.muted
        } else if self.light {
            surface.shade(-0.14)
        } else {
            surface.shade(0.16)
        };
        let accent = self.accent;
        // Pick two branch colours distinct from the accent (matching the map theme palette).
        let c1 = th.branches.first().copied().unwrap_or(self.cyan);
        let c3 = th
            .branches
            .iter()
            .copied()
            .find(|&b| color_distance_sq(b, c1) >= 400 && color_distance_sq(b, accent) >= 400)
            .or_else(|| th.branches.get(1).copied())
            .unwrap_or(self.magenta);

        format!(
            concat!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 256 256" width="256" height="256">"#, "\n",
                r#"  <!-- Branchwork Clean Fork icon (themed from Omarchy palette) -->"#, "\n",
                r#"  <rect x="10" y="10" width="236" height="236" rx="56" fill="{surface}" stroke="{border}" stroke-width="6"/>"#, "\n",
                r#"  <rect x="20" y="20" width="216" height="216" rx="46" fill="{bg}"/>"#, "\n",
                r#"  <g fill="none" stroke-linecap="round" stroke-width="14">"#, "\n",
                r#"    <path d="M88 128 C128 128 130 72 174 72" stroke="{c1}"/>"#, "\n",
                r#"    <path d="M88 128 L174 128" stroke="{accent}"/>"#, "\n",
                r#"    <path d="M88 128 C128 128 130 184 174 184" stroke="{c3}"/>"#, "\n",
                r#"  </g>"#, "\n",
                r#"  <circle cx="80" cy="128" r="30" fill="{accent}"/>"#, "\n",
                r#"  <circle cx="80" cy="128" r="12" fill="{bg}"/>"#, "\n",
                r#"  <circle cx="182" cy="72" r="17" fill="{c1}"/>"#, "\n",
                r#"  <circle cx="182" cy="128" r="17" fill="{accent}"/>"#, "\n",
                r#"  <circle cx="182" cy="184" r="17" fill="{c3}"/>"#, "\n",
                r#"</svg>"#, "\n",
            ),
            surface = surface.to_hex(),
            border = border.to_hex(),
            bg = bg.to_hex(),
            c1 = c1.to_hex(),
            accent = accent.to_hex(),
            c3 = c3.to_hex(),
        )
    }

    /// Matte Black fallback palette (default icon colours when not following an Omarchy theme).
    pub fn matte_black_fallback() -> Self {
        Self::parse_colors_toml(
            "mode = \"dark\"\n\
             background = \"#121212\"\n\
             lighter_background = \"#1e1e1e\"\n\
             muted = \"#333333\"\n\
             foreground = \"#bebebe\"\n\
             accent = \"#e68e0d\"\n\
             cyan = \"#ffc107\"\n\
             yellow = \"#ffc107\"\n\
             green = \"#ffc107\"\n\
             red = \"#d35f5f\"\n\
             magenta = \"#d35f5f\"\n\
             blue = \"#e68e0d\"\n",
            false,
        )
    }

    /// Clean light fallback palette (used when UI theme is explicitly set to Light).
    pub fn light_fallback() -> Self {
        Self::parse_colors_toml(
            "mode = \"light\"\n\
             background = \"#f6f7f9\"\n\
             lighter_background = \"#e5e9f0\"\n\
             muted = \"#cbd2de\"\n\
             foreground = \"#1f2937\"\n\
             accent = \"#2563eb\"\n\
             cyan = \"#0d9488\"\n\
             magenta = \"#7c3aed\"\n",
            true,
        )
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
                radius: 8.0,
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
        "System (Omarchy)"
    } else {
        name
    }
}

/// How the default map canvas theme (`"Omarchy"`) resolves relative to the
/// app's 3-mode interface theme (`System`, `Light`, `Dark`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SystemCanvasMode {
    FollowSystem,
    Light,
    Dark,
}

static SYSTEM_CANVAS_MODE: AtomicU8 = AtomicU8::new(0);

/// Sets how the default map canvas theme resolves when the app switches
/// between `System`, `Light`, and `Dark` interface modes.
pub fn set_system_canvas_mode(mode: SystemCanvasMode) {
    let v = match mode {
        SystemCanvasMode::FollowSystem => 0,
        SystemCanvasMode::Light => 1,
        SystemCanvasMode::Dark => 2,
    };
    SYSTEM_CANVAS_MODE.store(v, Ordering::Relaxed);
}

pub fn system_canvas_mode() -> SystemCanvasMode {
    match SYSTEM_CANVAS_MODE.load(Ordering::Relaxed) {
        1 => SystemCanvasMode::Light,
        2 => SystemCanvasMode::Dark,
        _ => SystemCanvasMode::FollowSystem,
    }
}

fn resolve_system_theme(mode: SystemCanvasMode, omarchy_theme: &Theme) -> Theme {
    match mode {
        SystemCanvasMode::FollowSystem => omarchy_theme.clone(),
        SystemCanvasMode::Light => builtin_themes()
            .iter()
            .find(|t| t.name.eq_ignore_ascii_case("Paper"))
            .cloned()
            .unwrap_or_else(|| omarchy_theme.clone()),
        SystemCanvasMode::Dark => builtin_themes()
            .iter()
            .find(|t| t.name.eq_ignore_ascii_case("Midnight"))
            .cloned()
            .unwrap_or_else(|| omarchy_theme.clone()),
    }
}

/// Returns the resolved [`Theme`] for `name`. Unknown names fall back to the
/// system canvas theme (matching `DEFAULT_THEME` and [`SystemCanvasMode`]).
pub fn by_name(name: &str) -> Theme {
    if name.eq_ignore_ascii_case(OMARCHY_THEME) {
        return resolve_system_theme(system_canvas_mode(), &ensure_omarchy_cached().1);
    }
    builtin_themes()
        .iter()
        .find(|t| t.name.eq_ignore_ascii_case(name))
        .cloned()
        .unwrap_or_else(|| resolve_system_theme(system_canvas_mode(), &ensure_omarchy_cached().1))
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
    pub text_underline: bool,
    pub strikethrough: bool,
    pub text_align: TextAlign,
    pub max_width: Option<f32>,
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
            text_underline: style.underline.unwrap_or(false),
            strikethrough: style.strikethrough.unwrap_or(false),
            text_align: style.text_align.unwrap_or(TextAlign::Center),
            max_width: style.max_width,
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

/// Zero-allocation lookup of `(depth, main-branch index)` for a single topic.
pub fn branch_index_of(root: &Topic, id: &str) -> Option<(usize, usize)> {
    if root.id == id {
        return Some((0, 0));
    }
    fn go(t: &Topic, id: &str, depth: usize, branch: usize) -> Option<(usize, usize)> {
        if t.id == id {
            return Some((depth, branch));
        }
        for c in &t.children {
            if let Some(found) = go(c, id, depth + 1, branch) {
                return Some(found);
            }
        }
        None
    }
    for (i, c) in root.children.iter().enumerate() {
        if let Some(found) = go(c, id, 1, i) {
            return Some(found);
        }
    }
    None
}

/// Zero-allocation lookup of a topic's effective branch line colour, inheriting
/// from the nearest ancestor that sets one.
pub fn inherited_line_color(root: &Topic, id: &str) -> Option<Color> {
    fn go(t: &Topic, id: &str, inherited: Option<Color>) -> Option<Option<Color>> {
        let own = t.style.line_color.or(inherited);
        if t.id == id {
            return Some(own);
        }
        for c in &t.children {
            if let Some(found) = go(c, id, own) {
                return Some(found);
            }
        }
        None
    }
    go(root, id, None).flatten()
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

    #[test]
    fn omarchy_rounding_has_minimum_radius() {
        let th = OmarchyPalette { rounding: 0, ..Default::default() }.to_map_theme();
        assert!(th.radius >= 8.0, "expected radius >= 8.0, got {}", th.radius);
        assert_eq!(by_name("Matte").radius, 8.0);
        assert_eq!(display_label(OMARCHY_THEME), "System (Omarchy)");
    }

    #[test]
    fn system_canvas_mode_resolution() {
        let live = OmarchyPalette {
            background: c(0x04222b),
            accent: c(0x17e0c8),
            rounding: 10,
            ..Default::default()
        }
        .to_map_theme();
        assert_eq!(resolve_system_theme(SystemCanvasMode::FollowSystem, &live).background, c(0x04222b));
        assert_eq!(resolve_system_theme(SystemCanvasMode::Light, &live).name, "Paper");
        assert_eq!(resolve_system_theme(SystemCanvasMode::Dark, &live).name, "Midnight");
    }

    #[test]
    fn zero_alloc_topic_lookups_match_full_maps() {
        let mut root = Topic::new("Root");
        root.style.line_color = Some(c(0x112233));
        let mut b0 = Topic::new("Branch 0");
        let b0c = Topic::new("Child 0");
        let b0g = Topic::new("Grandchild 0");
        let mut b0c = b0c;
        b0c.children.push(b0g);
        b0.children.push(b0c);

        let mut b1 = Topic::new("Branch 1");
        b1.style.line_color = Some(c(0xaa5500));
        let b1c = Topic::new("Child 1");
        b1.children.push(b1c);

        root.children.push(b0);
        root.children.push(b1);

        let all_idx = branch_indices(&root);
        let all_lines = line_colors(&root);
        for (id, d, b) in &all_idx {
            assert_eq!(branch_index_of(&root, id), Some((*d, *b)));
            assert_eq!(inherited_line_color(&root, id), all_lines.get(id).copied());
        }
        assert_eq!(branch_index_of(&root, "missing"), None);
        assert_eq!(inherited_line_color(&root, "missing"), None);
    }

    #[test]
    fn app_icon_svg_uses_palette_colors_and_is_valid_xml() {
        let dark = OmarchyPalette::parse_colors_toml(
            "mode = \"dark\"\nbackground = \"#0B0C16\"\nlighter_background = \"#151828\"\nmuted = \"#2d3450\"\naccent = \"#82FB9C\"\ncyan = \"#7cf8f7\"\nblue = \"#829dd4\"\n",
            false,
        );
        let svg = dark.app_icon_svg();
        assert!(svg.contains("#0b0c16"));
        assert!(svg.contains("#82fb9c"));
        crate::io::parse_xml(&svg).expect("dark icon SVG parses as XML");

        let light = OmarchyPalette::light_fallback().app_icon_svg();
        assert!(light.contains("#2563eb"));
        crate::io::parse_xml(&light).expect("light icon SVG parses as XML");

        let matte = OmarchyPalette::matte_black_fallback().app_icon_svg();
        for hex in ["#121212", "#1e1e1e", "#333333", "#e68e0d", "#ffc107", "#d35f5f"] {
            assert!(matte.contains(hex), "expected Matte Black icon SVG to contain {hex}");
        }
        crate::io::parse_xml(&matte).expect("matte black icon SVG parses as XML");
    }
}
