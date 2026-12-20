//! A few remembered preferences, kept in a small text file:
//! `%APPDATA%\Branchwork\settings.txt` or `~/.config/branchwork/settings.txt`.

use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum UiTheme {
    Omarchy,
    System,
    Light,
    Dark,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Settings {
    pub theme: UiTheme,
    pub inspector_open: bool,
    pub vault_panel_open: bool,
    pub vault: Option<PathBuf>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: UiTheme::Omarchy,
            inspector_open: true,
            vault_panel_open: true,
            vault: None,
        }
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

pub fn theme_name(t: UiTheme) -> &'static str {
    match t {
        UiTheme::Omarchy => "omarchy",
        UiTheme::System => "system",
        UiTheme::Light => "light",
        UiTheme::Dark => "dark",
    }
}

impl Settings {
    pub fn load() -> Self {
        let mut s = Self::default();
        let Some(text) = path().and_then(|p| std::fs::read_to_string(p).ok()) else { return s };
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else { continue };
            match (k.trim(), v.trim()) {
                ("theme", "omarchy") => s.theme = UiTheme::Omarchy,
                ("theme", "light") => s.theme = UiTheme::Light,
                ("theme", "dark") => s.theme = UiTheme::Dark,
                ("theme", "system") => s.theme = UiTheme::System,
                ("inspector", v) => s.inspector_open = v != "closed",
                ("vault_panel", v) => s.vault_panel_open = v != "closed",
                ("vault", v) if !v.is_empty() => {
                    let p = PathBuf::from(v);
                    if p.is_dir() {
                        s.vault = Some(p);
                    }
                }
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
        let mut text = format!(
            "theme={}\ninspector={}\nvault_panel={}\n",
            theme_name(self.theme),
            if self.inspector_open { "open" } else { "closed" },
            if self.vault_panel_open { "open" } else { "closed" },
        );
        if let Some(v) = &self.vault {
            text.push_str(&format!("vault={}\n", v.display()));
        }
        let _ = std::fs::write(p, text);
    }
}
