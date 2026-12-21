//! Live Omarchy theme, Hyprland corner-rounding watcher, friendly 3-mode
//! UI styling, and system sans-serif font family loading.
//!
//! Follows the same event-driven conventions as Omarchy's native apps:
//! - Watches `~/.local/state/omarchy/current/theme/colors.toml` (and parent
//!   directories / nearest existing ancestor) via Linux `inotify`, re-arming
//!   watches after every change since theme switches replace files/symlinks.
//! - Queries `hyprctl -j getoption decoration:rounding` on start and whenever
//!   Hyprland's event socket announces `configreloaded>>`, with no polling.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use bw_core::model::Color;
use bw_core::theme::{self, OmarchyPalette};
use eframe::egui::{
    self, Color32, FontData, FontDefinitions, FontFamily, FontId, RichText, Rounding, Stroke, TextStyle,
    ThemePreference,
};

use crate::c32;
use crate::settings::UiTheme;

/// Cohesive UI typography scale shared across panels, menus, toolbars, and outline.
pub const UI_FONT_SMALL: f32 = 11.5;
pub const UI_FONT_BODY: f32 = 13.0;
pub const UI_FONT_BUTTON: f32 = 13.0;
pub const UI_FONT_MONOSPACE: f32 = 12.5;
pub const UI_FONT_SECTION: f32 = 13.5;
pub const UI_FONT_HEADING: f32 = 15.5;

pub fn ui_body(text: impl Into<String>) -> RichText {
    RichText::new(text).font(FontId::proportional(UI_FONT_BODY))
}

pub fn ui_bold(text: impl Into<String>) -> RichText {
    RichText::new(text).font(font_id(UI_FONT_BODY, true, false, false)).strong()
}

pub fn ui_panel_title(text: impl Into<String>) -> RichText {
    RichText::new(text).font(font_id(UI_FONT_SECTION, true, false, false)).strong()
}

pub fn ui_small(text: impl Into<String>) -> RichText {
    RichText::new(text).font(FontId::proportional(UI_FONT_SMALL))
}

static HAS_BOLD_FONT: AtomicBool = AtomicBool::new(false);
static HAS_ITALIC_FONT: AtomicBool = AtomicBool::new(false);
static HAS_BOLD_ITALIC_FONT: AtomicBool = AtomicBool::new(false);

const FONT_REGULAR_CANDIDATES: &[&str] = &[
    "/usr/share/fonts/noto/NotoSans-Regular.ttf",
    "/usr/share/fonts/liberation/LiberationSans-Regular.ttf",
    "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
    "/usr/share/fonts/TTF/DejaVuSans.ttf",
    r"C:\Windows\Fonts\segoeui.ttf",
    "/System/Library/Fonts/Supplemental/Arial.ttf",
];

const FONT_BOLD_CANDIDATES: &[&str] = &[
    "/usr/share/fonts/noto/NotoSans-Bold.ttf",
    "/usr/share/fonts/liberation/LiberationSans-Bold.ttf",
    "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
    "/usr/share/fonts/TTF/DejaVuSans-Bold.ttf",
    r"C:\Windows\Fonts\segoeuib.ttf",
    "/System/Library/Fonts/Supplemental/Arial Bold.ttf",
];

const FONT_ITALIC_CANDIDATES: &[&str] = &[
    "/usr/share/fonts/noto/NotoSans-Italic.ttf",
    "/usr/share/fonts/liberation/LiberationSans-Italic.ttf",
    "/usr/share/fonts/truetype/dejavu/DejaVuSans-Oblique.ttf",
    "/usr/share/fonts/TTF/DejaVuSans-Oblique.ttf",
    r"C:\Windows\Fonts\segoeuii.ttf",
    "/System/Library/Fonts/Supplemental/Arial Italic.ttf",
];

const FONT_BOLD_ITALIC_CANDIDATES: &[&str] = &[
    "/usr/share/fonts/noto/NotoSans-BoldItalic.ttf",
    "/usr/share/fonts/liberation/LiberationSans-BoldItalic.ttf",
    "/usr/share/fonts/truetype/dejavu/DejaVuSans-BoldOblique.ttf",
    "/usr/share/fonts/TTF/DejaVuSans-BoldOblique.ttf",
    r"C:\Windows\Fonts\segoeuiz.ttf",
    "/System/Library/Fonts/Supplemental/Arial Bold Italic.ttf",
];

const FONT_SYMBOL_CANDIDATES: &[&str] = &[
    "/usr/share/fonts/noto/NotoSansSymbols-Regular.ttf",
    "/usr/share/fonts/noto/NotoSansSymbols2-Regular.ttf",
    "/usr/share/fonts/TTF/DejaVuSans.ttf",
    "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
];

fn load_first_font(candidates: &[&str]) -> Option<Vec<u8>> {
    for path in candidates {
        if let Ok(bytes) = std::fs::read(path) {
            return Some(bytes);
        }
    }
    None
}

/// Loads system sans-serif fonts (Regular, Bold, Italic, BoldItalic) plus
/// symbol fallback fonts once at startup while preserving egui's built-in
/// fallback fonts for symbols/emoji.
pub fn setup_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();

    let mut has_sys_regular = false;
    if let Some(data) = load_first_font(FONT_REGULAR_CANDIDATES) {
        fonts.font_data.insert("sys_regular".to_string(), FontData::from_owned(data));
        fonts.families.entry(FontFamily::Proportional).or_default().insert(0, "sys_regular".to_string());
        has_sys_regular = true;
    }

    // Load symbol fallbacks so arrows, chevrons, checkmarks, and geometric
    // shapes render cleanly in tooltips, help text, and user-typed topics.
    let mut symbol_names: Vec<String> = Vec::new();
    let mut loaded_dejavu = false;
    for path in FONT_SYMBOL_CANDIDATES {
        if symbol_names.len() >= 3 {
            break;
        }
        let is_dejavu = path.contains("DejaVuSans.ttf");
        if is_dejavu && loaded_dejavu {
            continue;
        }
        if let Ok(bytes) = std::fs::read(path) {
            let name = format!("sys_sym_{}", symbol_names.len());
            fonts.font_data.insert(name.clone(), FontData::from_owned(bytes));
            symbol_names.push(name);
            if is_dejavu {
                loaded_dejavu = true;
            }
        }
    }

    if !symbol_names.is_empty() {
        let prop = fonts.families.entry(FontFamily::Proportional).or_default();
        let insert_at = usize::from(has_sys_regular).min(prop.len());
        for (i, name) in symbol_names.iter().enumerate() {
            prop.insert(insert_at + i, name.clone());
        }
        let mono = fonts.families.entry(FontFamily::Monospace).or_default();
        for name in &symbol_names {
            mono.push(name.clone());
        }
    }

    let prop_fallback: Vec<String> =
        fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();

    let mut register_variant = |name: &str, family: &str, candidates: &[&str], flag: &AtomicBool| {
        let mut entries = prop_fallback.clone();
        if let Some(data) = load_first_font(candidates) {
            fonts.font_data.insert(name.to_string(), FontData::from_owned(data));
            entries.insert(0, name.to_string());
            flag.store(true, Ordering::Relaxed);
        } else {
            flag.store(false, Ordering::Relaxed);
        }
        fonts.families.insert(FontFamily::Name(family.into()), entries);
    };

    register_variant("sys_bold", "bold", FONT_BOLD_CANDIDATES, &HAS_BOLD_FONT);
    register_variant("sys_italic", "italic", FONT_ITALIC_CANDIDATES, &HAS_ITALIC_FONT);
    register_variant("sys_bold_italic", "bold_italic", FONT_BOLD_ITALIC_CANDIDATES, &HAS_BOLD_ITALIC_FONT);

    ctx.set_fonts(fonts);
}

pub fn font_id(size: f32, bold: bool, italic: bool, code: bool) -> FontId {
    if code {
        return FontId::monospace(size);
    }
    let family = match (bold, italic) {
        (true, true) => {
            if HAS_BOLD_ITALIC_FONT.load(Ordering::Relaxed) {
                FontFamily::Name("bold_italic".into())
            } else if HAS_BOLD_FONT.load(Ordering::Relaxed) {
                FontFamily::Name("bold".into())
            } else if HAS_ITALIC_FONT.load(Ordering::Relaxed) {
                FontFamily::Name("italic".into())
            } else {
                FontFamily::Proportional
            }
        }
        (true, false) => {
            if HAS_BOLD_FONT.load(Ordering::Relaxed) {
                FontFamily::Name("bold".into())
            } else {
                FontFamily::Proportional
            }
        }
        (false, true) => {
            if HAS_ITALIC_FONT.load(Ordering::Relaxed) {
                FontFamily::Name("italic".into())
            } else {
                FontFamily::Proportional
            }
        }
        (false, false) => FontFamily::Proportional,
    };
    FontId::new(size, family)
}

pub fn has_bold_font() -> bool {
    HAS_BOLD_FONT.load(Ordering::Relaxed)
}

pub fn has_italic_font() -> bool {
    HAS_ITALIC_FONT.load(Ordering::Relaxed)
}

pub fn has_bold_italic_font() -> bool {
    HAS_BOLD_ITALIC_FONT.load(Ordering::Relaxed)
}

const LIGHT_ACCENT: Color32 = Color32::from_rgb(0x25, 0x63, 0xeb);
const DARK_ACCENT: Color32 = Color32::from_rgb(0xe6, 0x8e, 0x0d);

/// Accent colour used for selections, hyperlinks, and cursors.
pub fn accent_color(ui_theme: UiTheme, palette: &OmarchyPalette) -> Color32 {
    if ui_theme == UiTheme::System && palette.from_omarchy {
        c32(palette.accent)
    } else if ui_theme == UiTheme::Light {
        LIGHT_ACCENT
    } else {
        DARK_ACCENT
    }
}

/// Palette used to colour the Clean Fork app icon for the current UI theme mode.
pub fn icon_palette(ui_theme: UiTheme, palette: &OmarchyPalette) -> OmarchyPalette {
    match ui_theme {
        UiTheme::System if palette.from_omarchy => palette.clone(),
        UiTheme::Light => OmarchyPalette::light_fallback(),
        UiTheme::Dark | UiTheme::System => OmarchyPalette::matte_black_fallback(),
    }
}

/// Renders the Clean Fork window/taskbar icon as 128×128 RGBA `egui::IconData`.
pub fn icon_data_for_theme(ui_theme: UiTheme, palette: &OmarchyPalette) -> Option<egui::IconData> {
    let svg = icon_palette(ui_theme, palette).app_icon_svg();
    let rgba = bw_core::export::png::icon_svg_to_rgba(&svg, 128).ok()?;
    Some(egui::IconData { rgba, width: 128, height: 128 })
}

fn write_atomic(path: &std::path::Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("create {}: {e}", parent.display()))?;
    }
    let tmp = path.with_extension(format!("tmp.{}", std::process::id()));
    std::fs::write(&tmp, bytes).map_err(|e| format!("write {}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, path).map_err(|e| format!("rename {}: {e}", path.display()))
}

/// Writes the themed Clean Fork SVG and 256×256 PNG into the user's hicolor
/// icon theme (`~/.local/share/icons/hicolor/`) and refreshes the icon cache.
pub fn sync_desktop_icon(palette: &OmarchyPalette) -> Result<(), String> {
    let data_home = std::env::var_os("XDG_DATA_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".local/share")))
        .ok_or("could not locate XDG_DATA_HOME or HOME")?;

    let hicolor = data_home.join("icons/hicolor");
    let svg = palette.app_icon_svg();
    let png = bw_core::export::png::icon_svg_to_png(&svg, 256)?;

    write_atomic(&hicolor.join("scalable/apps/branchwork.svg"), svg.as_bytes())?;
    write_atomic(&hicolor.join("256x256/apps/branchwork.png"), &png)?;

    let _ = std::process::Command::new("gtk-update-icon-cache")
        .args(["-f", "-t"])
        .arg(&hicolor)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
    Ok(())
}

fn mix(a: Color, b: Color, t: f32) -> Color {
    let t = t.clamp(0.0, 1.0);
    let ch = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round().clamp(0.0, 255.0) as u8;
    Color::rgb(ch(a.r, b.r), ch(a.g, b.g), ch(a.b, b.b))
}

fn set_widget_visuals(
    w: &mut egui::style::WidgetVisuals,
    rounding: Rounding,
    bg: Color32,
    border: Color32,
    fg: Color32,
    fg_width: f32,
) {
    w.rounding = rounding;
    w.bg_fill = bg;
    w.weak_bg_fill = bg;
    w.bg_stroke = Stroke::new(1.0_f32, border);
    w.fg_stroke = Stroke::new(fg_width, fg);
}

fn apply_typography(s: &mut egui::Style) {
    s.text_styles.insert(TextStyle::Small, FontId::proportional(UI_FONT_SMALL));
    s.text_styles.insert(TextStyle::Body, FontId::proportional(UI_FONT_BODY));
    s.text_styles.insert(TextStyle::Button, FontId::proportional(UI_FONT_BUTTON));
    s.text_styles.insert(TextStyle::Monospace, FontId::monospace(UI_FONT_MONOSPACE));
    s.text_styles.insert(TextStyle::Heading, font_id(UI_FONT_HEADING, true, false, false));
    s.spacing.interact_size.y = 22.0;
}

fn apply_light_style(ctx: &egui::Context, widget_r: Rounding, menu_r: Rounding, window_r: Rounding, accent: Color32) {
    let rgb = |hex: u32| Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8);
    ctx.style_mut_of(egui::Theme::Light, |s| {
        s.spacing.button_padding = egui::vec2(8.0, 4.0);
        apply_typography(s);
        s.visuals = egui::Visuals::light();
        let v = &mut s.visuals;
        v.window_rounding = window_r;
        v.menu_rounding = menu_r;
        v.panel_fill = rgb(0xf6f7f9);
        v.window_fill = rgb(0xffffff);
        v.window_stroke = Stroke::new(1.0_f32, rgb(0xd8dde6));
        v.extreme_bg_color = rgb(0xffffff);
        v.faint_bg_color = rgb(0xedf0f5);
        v.code_bg_color = rgb(0xeef1f6);
        v.selection.bg_fill = accent.gamma_multiply(0.18);
        v.selection.stroke = Stroke::new(1.0_f32, rgb(0x111827));
        v.hyperlink_color = accent;
        v.text_cursor.stroke.color = accent;
        v.override_text_color = None;

        let w = &mut v.widgets;
        set_widget_visuals(&mut w.noninteractive, widget_r, rgb(0xf6f7f9), rgb(0xd8dde6), rgb(0x1f2937), 1.0);
        set_widget_visuals(&mut w.inactive, widget_r, rgb(0xebedf2), rgb(0xd1d5db), rgb(0x1f2937), 1.0);
        set_widget_visuals(&mut w.hovered, widget_r, rgb(0xe0e5ee), rgb(0x9ca3af), rgb(0x111827), 1.5);
        set_widget_visuals(&mut w.active, widget_r, accent.gamma_multiply(0.16), accent, rgb(0x111827), 1.8);
        set_widget_visuals(&mut w.open, widget_r, rgb(0xe6eaf2), rgb(0x9ca3af), rgb(0x111827), 1.0);
    });
}

fn apply_dark_style(ctx: &egui::Context, widget_r: Rounding, menu_r: Rounding, window_r: Rounding, accent: Color32) {
    let rgb = |hex: u32| Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8);
    ctx.style_mut_of(egui::Theme::Dark, |s| {
        s.spacing.button_padding = egui::vec2(8.0, 4.0);
        apply_typography(s);
        s.visuals = egui::Visuals::dark();
        let v = &mut s.visuals;
        v.window_rounding = window_r;
        v.menu_rounding = menu_r;
        v.panel_fill = rgb(0x181a1f);
        v.window_fill = rgb(0x1e2127);
        v.window_stroke = Stroke::new(1.0_f32, rgb(0x323741));
        v.extreme_bg_color = rgb(0x121418);
        v.faint_bg_color = rgb(0x20232a);
        v.code_bg_color = rgb(0x252932);
        v.selection.bg_fill = rgb(0x4f3818);
        v.selection.stroke = Stroke::new(1.0_f32, rgb(0xf3f4f6));
        v.hyperlink_color = accent;
        v.text_cursor.stroke.color = accent;
        v.override_text_color = None;

        let w = &mut v.widgets;
        set_widget_visuals(&mut w.noninteractive, widget_r, rgb(0x181a1f), rgb(0x2d323b), rgb(0xd4d8e0), 1.0);
        set_widget_visuals(&mut w.inactive, widget_r, rgb(0x232730), rgb(0x303642), rgb(0xd4d8e0), 1.0);
        set_widget_visuals(&mut w.hovered, widget_r, rgb(0x2c313c), rgb(0x525a6b), rgb(0xf3f4f6), 1.5);
        set_widget_visuals(&mut w.active, widget_r, rgb(0x353b48), accent, rgb(0xf9fafb), 1.8);
        set_widget_visuals(&mut w.open, widget_r, rgb(0x262a34), rgb(0x454c5a), rgb(0xe5e7eb), 1.0);
    });
}

/// Applies the 3-mode UI theme (`System`, `Light`, `Dark`) with friendly
/// corner rounding and comfortable spacing to egui's theme styles, and keeps
/// the default map canvas theme synchronized.
pub fn apply_style(ctx: &egui::Context, ui_theme: UiTheme, palette: &OmarchyPalette) {
    theme::set_system_canvas_mode(match ui_theme {
        UiTheme::System => theme::SystemCanvasMode::FollowSystem,
        UiTheme::Light => theme::SystemCanvasMode::Light,
        UiTheme::Dark => theme::SystemCanvasMode::Dark,
    });
    let widget_rounding = Rounding::same((palette.rounding as f32).clamp(6.0, 10.0));
    let menu_rounding = Rounding::same((palette.rounding as f32).clamp(8.0, 12.0));
    let window_rounding = Rounding::same((palette.rounding as f32).clamp(10.0, 14.0));

    match ui_theme {
        UiTheme::System if palette.from_omarchy => {
            let pref = if palette.light { ThemePreference::Light } else { ThemePreference::Dark };
            ctx.set_theme(pref);
            let target = if palette.light { egui::Theme::Light } else { egui::Theme::Dark };
            let accent = c32(palette.accent);
            let panel = if palette.dark_background != palette.background {
                palette.dark_background
            } else {
                palette.darker_background
            };
            let border = c32(mix(panel, palette.muted, 0.45));
            let panel_c = c32(panel);
            let inactive_bg = c32(if palette.light {
                mix(panel, palette.lighter_background, 0.7)
            } else {
                palette.lighter_background
            });
            let hover_bg = c32(mix(palette.lighter_background, palette.selection, 0.5));
            let sel_bg = c32(palette.selection);
            let fg = c32(palette.foreground);
            let bright_fg = c32(palette.bright_foreground);
            let muted = c32(palette.muted);

            ctx.style_mut_of(target, |s| {
                s.spacing.button_padding = egui::vec2(8.0, 4.0);
                apply_typography(s);
                let v = &mut s.visuals;
                v.dark_mode = !palette.light;
                v.window_rounding = window_rounding;
                v.menu_rounding = menu_rounding;
                v.panel_fill = panel_c;
                v.window_fill = panel_c;
                v.window_stroke = Stroke::new(1.0_f32, border);
                v.extreme_bg_color = c32(if palette.light { palette.lighter_background } else { palette.darker_background });
                v.faint_bg_color = c32(if palette.light { palette.darker_background } else { palette.background });
                v.code_bg_color = c32(palette.lighter_background);
                v.selection.bg_fill = sel_bg;
                v.selection.stroke = Stroke::new(1.0_f32, c32(theme::contrast_ink(palette.selection)));
                v.hyperlink_color = accent;
                v.text_cursor.stroke.color = accent;
                v.override_text_color = None;

                let w = &mut v.widgets;
                set_widget_visuals(&mut w.noninteractive, widget_rounding, panel_c, border, fg, 1.0);
                set_widget_visuals(&mut w.inactive, widget_rounding, inactive_bg, border, fg, 1.0);
                set_widget_visuals(&mut w.hovered, widget_rounding, hover_bg, muted, bright_fg, 1.5);
                set_widget_visuals(&mut w.active, widget_rounding, sel_bg, accent, bright_fg, 1.8);
                set_widget_visuals(&mut w.open, widget_rounding, inactive_bg, muted, fg, 1.0);
            });
        }
        UiTheme::System => {
            ctx.set_theme(ThemePreference::System);
            apply_light_style(ctx, widget_rounding, menu_rounding, window_rounding, LIGHT_ACCENT);
            apply_dark_style(ctx, widget_rounding, menu_rounding, window_rounding, DARK_ACCENT);
        }
        UiTheme::Light => {
            ctx.set_theme(ThemePreference::Light);
            apply_light_style(ctx, widget_rounding, menu_rounding, window_rounding, LIGHT_ACCENT);
        }
        UiTheme::Dark => {
            ctx.set_theme(ThemePreference::Dark);
            apply_dark_style(ctx, widget_rounding, menu_rounding, window_rounding, DARK_ACCENT);
        }
    }
}

pub struct OmarchyWatcher {
    latest: Arc<Mutex<Option<OmarchyPalette>>>,
    stop: Arc<AtomicBool>,
    threads: Vec<JoinHandle<()>>,
    #[cfg(target_os = "linux")]
    stop_fd: i32,
}

impl OmarchyWatcher {
    /// Loads the current Omarchy palette immediately (including Hyprland
    /// rounding if running on Hyprland), caches it in `bw_core::theme`, and
    /// spawns event-driven background watchers that repaint egui on changes.
    pub fn start(ctx: &egui::Context) -> (OmarchyPalette, Self) {
        let rounding_val = query_hyprland_rounding().unwrap_or(0);
        let mut initial = OmarchyPalette::load_from_system();
        initial.rounding = rounding_val;
        theme::set_omarchy_palette(initial.clone());

        let latest = Arc::new(Mutex::new(None));
        let stop = Arc::new(AtomicBool::new(false));
        let shared_rounding = Arc::new(AtomicU32::new(rounding_val));
        let mut threads = Vec::new();

        #[cfg(target_os = "linux")]
        let stop_fd = {
            let fd = unsafe { libc::eventfd(0, libc::EFD_NONBLOCK | libc::EFD_CLOEXEC) };
            let latest_file = latest.clone();
            let ctx_file = ctx.clone();
            let stop_file = stop.clone();
            let round_file = shared_rounding.clone();
            let init_file = initial.clone();
            if let Ok(handle) = std::thread::Builder::new().name("omarchy-theme-watch".into()).spawn(move || {
                linux_watch_theme(fd, init_file, round_file, stop_file, latest_file, ctx_file);
            }) {
                threads.push(handle);
            }

            if std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_some() {
                let latest_hypr = latest.clone();
                let ctx_hypr = ctx.clone();
                let stop_hypr = stop.clone();
                let round_hypr = shared_rounding;
                if let Ok(handle) = std::thread::Builder::new().name("omarchy-hypr-watch".into()).spawn(move || {
                    watch_hyprland_rounding(round_hypr, stop_hypr, latest_hypr, ctx_hypr);
                }) {
                    threads.push(handle);
                }
            }
            fd
        };

        #[cfg(not(target_os = "linux"))]
        let _ = shared_rounding;

        (
            initial,
            Self {
                latest,
                stop,
                threads,
                #[cfg(target_os = "linux")]
                stop_fd,
            },
        )
    }

    /// Returns the newest Omarchy palette if a theme or rounding change arrived.
    pub fn poll(&self) -> Option<OmarchyPalette> {
        self.latest.lock().ok().and_then(|mut slot| slot.take())
    }

    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        #[cfg(target_os = "linux")]
        if self.stop_fd >= 0 {
            let one: u64 = 1;
            unsafe {
                libc::write(self.stop_fd, (&one as *const u64).cast(), std::mem::size_of::<u64>());
            }
        }
        for handle in self.threads.drain(..) {
            let _ = handle.join();
        }
    }
}

impl Drop for OmarchyWatcher {
    fn drop(&mut self) {
        self.stop();
        #[cfg(target_os = "linux")]
        if self.stop_fd >= 0 {
            unsafe {
                libc::close(self.stop_fd);
            }
            self.stop_fd = -1;
        }
    }
}

/// Queries Hyprland's effective `decoration:rounding` via `hyprctl -j`.
fn query_hyprland_rounding() -> Option<u32> {
    std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE")?;
    let out = std::process::Command::new("hyprctl")
        .args(["-j", "getoption", "decoration:rounding"])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).ok()?;
    v.get("int").and_then(|n| n.as_i64()).and_then(|n| u32::try_from(n).ok())
}

#[cfg(target_os = "linux")]
fn store_latest(latest: &Mutex<Option<OmarchyPalette>>, palette: OmarchyPalette, ctx: &egui::Context) {
    if let Ok(mut slot) = latest.lock() {
        *slot = Some(palette);
    }
    ctx.request_repaint();
}

#[cfg(target_os = "linux")]
fn watch_hyprland_rounding(
    shared_rounding: Arc<AtomicU32>,
    stop: Arc<AtomicBool>,
    latest: Arc<Mutex<Option<OmarchyPalette>>>,
    ctx: egui::Context,
) {
    use std::io::{BufRead, BufReader};
    use std::os::unix::net::UnixStream;
    use std::path::PathBuf;
    use std::time::Duration;

    let (Ok(run), Ok(sig)) = (std::env::var("XDG_RUNTIME_DIR"), std::env::var("HYPRLAND_INSTANCE_SIGNATURE")) else {
        return;
    };
    let sock_path = PathBuf::from(run).join("hypr").join(sig).join(".socket2.sock");
    let mut backoff = Duration::from_secs(1);

    while !stop.load(Ordering::Relaxed) {
        match UnixStream::connect(&sock_path) {
            Ok(stream) => {
                backoff = Duration::from_secs(1);
                let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                // Re-query on connect in case a reload happened while disconnected.
                refresh_rounding(&shared_rounding, &latest, &ctx);

                let mut reader = BufReader::new(stream);
                let mut line = String::new();
                while !stop.load(Ordering::Relaxed) {
                    line.clear();
                    if line.capacity() > 4096 {
                        line.shrink_to(4096);
                    }
                    match reader.read_line(&mut line) {
                        Ok(0) => break, // disconnected
                        Ok(_) => {
                            if line.starts_with("configreloaded>>") {
                                refresh_rounding(&shared_rounding, &latest, &ctx);
                            }
                        }
                        Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {
                            continue;
                        }
                        Err(_) => break,
                    }
                }
            }
            Err(_) => {
                let mut waited = Duration::ZERO;
                while waited < backoff && !stop.load(Ordering::Relaxed) {
                    let step = Duration::from_millis(250);
                    std::thread::sleep(step);
                    waited += step;
                }
                backoff = (backoff * 2).min(Duration::from_secs(60));
            }
        }
    }
}

#[cfg(target_os = "linux")]
fn refresh_rounding(shared_rounding: &AtomicU32, latest: &Mutex<Option<OmarchyPalette>>, ctx: &egui::Context) {
    let Some(r) = query_hyprland_rounding() else { return };
    let prev = shared_rounding.swap(r, Ordering::Relaxed);
    if prev != r {
        let mut palette = OmarchyPalette::load_from_system();
        palette.rounding = r;
        theme::set_omarchy_palette(palette.clone());
        store_latest(latest, palette, ctx);
    }
}

#[cfg(target_os = "linux")]
fn linux_watch_theme(
    stop_fd: i32,
    mut last: OmarchyPalette,
    shared_rounding: Arc<AtomicU32>,
    stop: Arc<AtomicBool>,
    latest: Arc<Mutex<Option<OmarchyPalette>>>,
    ctx: egui::Context,
) {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    use std::path::PathBuf;

    let ifd = unsafe { libc::inotify_init1(libc::IN_NONBLOCK | libc::IN_CLOEXEC) };
    if ifd < 0 {
        return;
    }

    let mask = libc::IN_CLOSE_WRITE
        | libc::IN_MOVED_TO
        | libc::IN_CREATE
        | libc::IN_DELETE
        | libc::IN_DELETE_SELF
        | libc::IN_MOVE_SELF
        | libc::IN_ATTRIB;

    let mut watches: Vec<i32> = Vec::new();
    let arm = |ifd: i32, watches: &mut Vec<i32>| {
        for wd in watches.drain(..) {
            unsafe {
                libc::inotify_rm_watch(ifd, wd);
            }
        }
        let mut paths: Vec<PathBuf> = Vec::new();
        for colors_toml in theme::omarchy_colors_candidates() {
            if let Some(theme_dir) = colors_toml.parent() {
                if let Some(cur_dir) = theme_dir.parent() {
                    let mut anc = cur_dir.to_path_buf();
                    while !anc.exists() {
                        if let Some(p) = anc.parent() {
                            anc = p.to_path_buf();
                        } else {
                            break;
                        }
                    }
                    if let Some(p) = anc.parent() {
                        paths.push(p.to_path_buf());
                    }
                    paths.push(anc);
                    paths.push(cur_dir.to_path_buf());
                }
                paths.push(theme_dir.to_path_buf());
            }
            paths.push(colors_toml);
        }
        paths.sort();
        paths.dedup();
        for p in paths {
            if !p.exists() {
                continue;
            }
            if let Ok(cstr) = CString::new(p.as_os_str().as_bytes()) {
                let wd = unsafe { libc::inotify_add_watch(ifd, cstr.as_ptr(), mask) };
                if wd >= 0 {
                    watches.push(wd);
                }
            }
        }
    };

    arm(ifd, &mut watches);
    let mut buf = [0u8; 4096];

    while !stop.load(Ordering::Relaxed) {
        let mut fds = [
            libc::pollfd { fd: ifd, events: libc::POLLIN, revents: 0 },
            libc::pollfd { fd: stop_fd, events: libc::POLLIN, revents: 0 },
        ];
        let nfds = if stop_fd >= 0 { 2 } else { 1 };
        let rc = unsafe { libc::poll(fds.as_mut_ptr(), nfds, -1) };
        if rc < 0 {
            if std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            break;
        }
        if rc == 0 || stop.load(Ordering::Relaxed) || (stop_fd >= 0 && (fds[1].revents & libc::POLLIN) != 0) {
            break;
        }
        if (fds[0].revents & libc::POLLIN) != 0 {
            // Drain pending inotify events.
            while unsafe { libc::read(ifd, buf.as_mut_ptr().cast(), buf.len()) } > 0 {}
            // Short 80 ms debounce so multi-file theme switches settle cleanly.
            if stop_fd >= 0 {
                let mut wait_stop = [libc::pollfd { fd: stop_fd, events: libc::POLLIN, revents: 0 }];
                unsafe {
                    libc::poll(wait_stop.as_mut_ptr(), 1, 80);
                }
                if stop.load(Ordering::Relaxed) || (wait_stop[0].revents & libc::POLLIN) != 0 {
                    break;
                }
            }
            while unsafe { libc::read(ifd, buf.as_mut_ptr().cast(), buf.len()) } > 0 {}
            arm(ifd, &mut watches);

            let mut next = OmarchyPalette::load_from_system();
            next.rounding = shared_rounding.load(Ordering::Relaxed);
            if next != last {
                last = next.clone();
                theme::set_omarchy_palette(next.clone());
                store_latest(&latest, next, &ctx);
            }
        }
    }

    for wd in watches {
        unsafe {
            libc::inotify_rm_watch(ifd, wd);
        }
    }
    unsafe {
        libc::close(ifd);
    }
}
