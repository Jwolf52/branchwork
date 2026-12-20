//! Live Omarchy theme and Hyprland corner-rounding watcher.
//!
//! Follows the same event-driven conventions as Omarchy's native apps:
//! - Watches `~/.local/state/omarchy/current/theme/colors.toml` (and parent
//!   directories / nearest existing ancestor) via Linux `inotify`, re-arming
//!   watches after every change since theme switches replace files/symlinks.
//! - Queries `hyprctl -j getoption decoration:rounding` on start and whenever
//!   Hyprland's event socket announces `configreloaded>>`, with no polling.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;

use bw_core::model::Color;
use bw_core::theme::{self, OmarchyPalette};
use eframe::egui::{self, Color32, Rounding, Stroke, ThemePreference};

use crate::c32;
use crate::settings::UiTheme;

/// Accent colour used for selections, hyperlinks, and cursors.
pub fn accent_color(ui_theme: UiTheme, palette: &OmarchyPalette) -> Color32 {
    if ui_theme == UiTheme::Omarchy || palette.from_omarchy {
        c32(palette.accent)
    } else {
        Color32::from_rgb(0xe6, 0x8e, 0x0d)
    }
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

/// Applies the Omarchy theme (or explicit Dark/Light/System visuals) and
/// Hyprland corner rounding to egui's theme styles.
pub fn apply_style(ctx: &egui::Context, ui_theme: UiTheme, palette: &OmarchyPalette) {
    let pref = match ui_theme {
        UiTheme::Omarchy => if palette.light { ThemePreference::Light } else { ThemePreference::Dark },
        UiTheme::System => ThemePreference::System,
        UiTheme::Light => ThemePreference::Light,
        UiTheme::Dark => ThemePreference::Dark,
    };
    ctx.set_theme(pref);

    let rounding = Rounding::same((palette.rounding.min(8)) as f32);
    let accent = accent_color(ui_theme, palette);

    if ui_theme == UiTheme::Omarchy {
        let target = if palette.light { egui::Theme::Light } else { egui::Theme::Dark };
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
            let v = &mut s.visuals;
            v.dark_mode = !palette.light;
            v.window_rounding = rounding;
            v.menu_rounding = rounding;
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
            set_widget_visuals(&mut w.noninteractive, rounding, panel_c, border, fg, 1.0);
            set_widget_visuals(&mut w.inactive, rounding, inactive_bg, border, fg, 1.0);
            set_widget_visuals(&mut w.hovered, rounding, hover_bg, muted, bright_fg, 1.5);
            set_widget_visuals(&mut w.active, rounding, sel_bg, accent, bright_fg, 2.0);
            set_widget_visuals(&mut w.open, rounding, inactive_bg, muted, fg, 1.0);
        });
        return;
    }

    let rgb = |hex: u32| Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8);
    ctx.style_mut_of(egui::Theme::Light, |s| {
        s.visuals = egui::Visuals::light();
        let v = &mut s.visuals;
        v.window_rounding = rounding;
        v.menu_rounding = rounding;
        let w = &mut v.widgets;
        for state in [&mut w.noninteractive, &mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
            state.rounding = rounding;
        }
        v.hyperlink_color = accent;
    });
    ctx.style_mut_of(egui::Theme::Dark, |s| {
        s.visuals = egui::Visuals::dark();
        let v = &mut s.visuals;
        v.window_rounding = rounding;
        v.menu_rounding = rounding;
        v.panel_fill = rgb(0x121212);
        v.window_fill = rgb(0x121212);
        v.window_stroke = Stroke::new(1.0_f32, rgb(0x333333));
        v.extreme_bg_color = rgb(0x090909);
        v.faint_bg_color = rgb(0x181818);
        v.code_bg_color = rgb(0x1e1e1e);
        v.selection.bg_fill = rgb(0x5c3d10);
        v.selection.stroke = Stroke::new(1.0_f32, rgb(0xf2f2f2));
        v.hyperlink_color = accent;
        v.text_cursor.stroke.color = accent;

        let w = &mut v.widgets;
        set_widget_visuals(&mut w.noninteractive, rounding, rgb(0x121212), rgb(0x2a2a2a), rgb(0xbebebe), 1.0);
        set_widget_visuals(&mut w.inactive, rounding, rgb(0x1e1e1e), rgb(0x1e1e1e), rgb(0xbebebe), 1.0);
        set_widget_visuals(&mut w.hovered, rounding, rgb(0x2a2a2a), rgb(0x555555), rgb(0xeaeaea), 1.5);
        set_widget_visuals(&mut w.active, rounding, rgb(0x333333), rgb(0xe68e0d), rgb(0xeaeaea), 2.0);
        set_widget_visuals(&mut w.open, rounding, rgb(0x1e1e1e), rgb(0x333333), rgb(0xbebebe), 1.0);
    });
}

pub struct OmarchyWatcher {
    rx: Receiver<OmarchyPalette>,
    stop: Arc<AtomicBool>,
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

        let (tx, rx) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let shared_rounding = Arc::new(AtomicU32::new(rounding_val));

        #[cfg(target_os = "linux")]
        let stop_fd = {
            let fd = unsafe { libc::eventfd(0, libc::EFD_NONBLOCK | libc::EFD_CLOEXEC) };
            let tx_file = tx.clone();
            let ctx_file = ctx.clone();
            let stop_file = stop.clone();
            let round_file = shared_rounding.clone();
            let init_file = initial.clone();
            let _ = std::thread::Builder::new().name("omarchy-theme-watch".into()).spawn(move || {
                linux_watch_theme(fd, init_file, round_file, stop_file, tx_file, ctx_file);
            });

            if std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_some() {
                let tx_hypr = tx;
                let ctx_hypr = ctx.clone();
                let stop_hypr = stop.clone();
                let round_hypr = shared_rounding;
                let _ = std::thread::Builder::new().name("omarchy-hypr-watch".into()).spawn(move || {
                    watch_hyprland_rounding(round_hypr, stop_hypr, tx_hypr, ctx_hypr);
                });
            }
            fd
        };

        #[cfg(not(target_os = "linux"))]
        let _ = (tx, shared_rounding);

        (
            initial,
            Self {
                rx,
                stop,
                #[cfg(target_os = "linux")]
                stop_fd,
            },
        )
    }

    /// Returns the newest Omarchy palette if a theme or rounding change arrived.
    pub fn poll(&self) -> Option<OmarchyPalette> {
        let mut latest = None;
        while let Ok(p) = self.rx.try_recv() {
            latest = Some(p);
        }
        latest
    }

    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
        #[cfg(target_os = "linux")]
        if self.stop_fd >= 0 {
            let one: u64 = 1;
            unsafe {
                libc::write(self.stop_fd, (&one as *const u64).cast(), std::mem::size_of::<u64>());
            }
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
fn watch_hyprland_rounding(
    shared_rounding: Arc<AtomicU32>,
    stop: Arc<AtomicBool>,
    tx: mpsc::Sender<OmarchyPalette>,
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
                refresh_rounding(&shared_rounding, &tx, &ctx);

                let mut reader = BufReader::new(stream);
                let mut line = String::new();
                while !stop.load(Ordering::Relaxed) {
                    line.clear();
                    match reader.read_line(&mut line) {
                        Ok(0) => break, // disconnected
                        Ok(_) => {
                            if line.starts_with("configreloaded>>") {
                                refresh_rounding(&shared_rounding, &tx, &ctx);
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
fn refresh_rounding(shared_rounding: &AtomicU32, tx: &mpsc::Sender<OmarchyPalette>, ctx: &egui::Context) {
    let Some(r) = query_hyprland_rounding() else { return };
    let prev = shared_rounding.swap(r, Ordering::Relaxed);
    if prev != r {
        let mut palette = OmarchyPalette::load_from_system();
        palette.rounding = r;
        theme::set_omarchy_palette(palette.clone());
        let _ = tx.send(palette);
        ctx.request_repaint();
    }
}

#[cfg(target_os = "linux")]
fn linux_watch_theme(
    stop_fd: i32,
    mut last: OmarchyPalette,
    shared_rounding: Arc<AtomicU32>,
    stop: Arc<AtomicBool>,
    tx: mpsc::Sender<OmarchyPalette>,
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
        if rc <= 0 || stop.load(Ordering::Relaxed) || (stop_fd >= 0 && (fds[1].revents & libc::POLLIN) != 0) {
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
                let _ = tx.send(next);
                ctx.request_repaint();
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
