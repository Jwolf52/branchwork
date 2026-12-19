//! A few remembered preferences, kept in a small text file:
//! `%APPDATA%\Branchwork\settings.txt` or `~/.config/branchwork/settings.txt`.

use std::path::PathBuf;

use eframe::egui::ThemePreference;

#[derive(Clone, PartialEq, Debug)]
pub struct Settings {
    pub theme: ThemePreference,
    pub inspector_open: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self { theme: ThemePreference::Dark, inspector_open: true }
    }
}

/// `%APPDATA%\Branchwork` or `~/.config/branchwork`.
pub fn config_dir() -> Option<PathBuf> {
    Some(if cfg!(windows) {
        PathBuf::from(std::env::var_os("APPDATA")?).join("Branchwork")
    } else if let Some(x) = std::env::var_os("XDG_CONFIG_HOME") {
        PathBuf::from(x).join("branchwork")
    } else {
        PathBuf::from(std::env::var_os("HOME")?).join(".config").join("branchwork")
    })
}

fn path() -> Option<PathBuf> {
    Some(config_dir()?.join("settings.txt"))
}

pub fn theme_name(t: ThemePreference) -> &'static str {
    match t {
        ThemePreference::System => "system",
        ThemePreference::Light => "light",
        ThemePreference::Dark => "dark",
    }
}

impl Settings {
    pub fn load() -> Self {
        let mut s = Self::default();
        let Some(text) = path().and_then(|p| std::fs::read_to_string(p).ok()) else { return s };
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else { continue };
            match (k.trim(), v.trim()) {
                ("theme", "light") => s.theme = ThemePreference::Light,
                ("theme", "dark") => s.theme = ThemePreference::Dark,
                ("theme", "system") => s.theme = ThemePreference::System,
                ("inspector", v) => s.inspector_open = v != "closed",
                _ => {}
            }
        }
        s
    }

    /// Best effort: a preference that can't be written is not worth an error.
    pub fn save(&self) {
        let Some(p) = path() else { return };
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let text = format!(
            "theme={}\ninspector={}\n",
            theme_name(self.theme),
            if self.inspector_open { "open" } else { "closed" }
        );
        let _ = std::fs::write(p, text);
    }
}
