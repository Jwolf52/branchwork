//! A few remembered preferences, kept in a small text file:
//! `%APPDATA%\Branchwork\settings.txt` or `~/.config/branchwork/settings.txt`.

use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum UiTheme {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ToolbarConfig {
    pub show_toolbar: bool,
    pub theme_button: bool,
    pub history: bool,
    pub view_modes: bool,
    pub topic_actions: bool,
    pub undo_redo: bool,
    pub text_style: bool,
    pub text_size: bool,
    pub text_align: bool,
    pub link: bool,
    pub fit: bool,
}

impl Default for ToolbarConfig {
    fn default() -> Self {
        Self {
            show_toolbar: true,
            theme_button: true,
            history: true,
            view_modes: true,
            topic_actions: true,
            undo_redo: true,
            text_style: true,
            text_size: true,
            text_align: true,
            link: true,
            fit: true,
        }
    }
}

impl ToolbarConfig {
    pub fn any_toolbar_items(&self) -> bool {
        self.history
            || self.view_modes
            || self.topic_actions
            || self.undo_redo
            || self.text_style
            || self.text_size
            || self.text_align
            || self.link
            || self.fit
    }

    pub fn set_all(&mut self, on: bool) {
        self.show_toolbar = on;
        self.theme_button = on;
        self.history = on;
        self.view_modes = on;
        self.topic_actions = on;
        self.undo_redo = on;
        self.text_style = on;
        self.text_size = on;
        self.text_align = on;
        self.link = on;
        self.fit = on;
    }
}

#[derive(Clone, PartialEq, Debug)]
pub struct Settings {
    pub theme: UiTheme,
    pub inspector_open: bool,
    pub vault_panel_open: bool,
    pub vault: Option<PathBuf>,
    pub top_bar: ToolbarConfig,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: UiTheme::System,
            inspector_open: true,
            vault_panel_open: false,
            vault: None,
            top_bar: ToolbarConfig::default(),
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
        UiTheme::System => "system",
        UiTheme::Light => "light",
        UiTheme::Dark => "dark",
    }
}

fn parse_bool_pref(v: &str) -> bool {
    !matches!(v, "off" | "false" | "0" | "hidden" | "closed")
}

fn on_off(b: bool) -> &'static str {
    if b { "on" } else { "off" }
}

pub fn parse_settings(text: &str) -> Settings {
    let mut s = Settings::default();
    for line in text.lines() {
        let Some((k, v)) = line.split_once('=') else { continue };
        match (k.trim(), v.trim()) {
            ("theme", "system" | "omarchy") => s.theme = UiTheme::System,
            ("theme", "light") => s.theme = UiTheme::Light,
            ("theme", "dark") => s.theme = UiTheme::Dark,
            ("inspector", v) => s.inspector_open = v != "closed",
            ("vault_panel", v) => s.vault_panel_open = v != "closed",
            ("vault", v) if !v.is_empty() => {
                let p = PathBuf::from(v);
                if p.is_dir() {
                    s.vault = Some(p);
                }
            }
            ("top_bar_show_toolbar", v) => s.top_bar.show_toolbar = parse_bool_pref(v),
            ("top_bar_theme_button", v) => s.top_bar.theme_button = parse_bool_pref(v),
            ("top_bar_history", v) => s.top_bar.history = parse_bool_pref(v),
            ("top_bar_view_modes", v) => s.top_bar.view_modes = parse_bool_pref(v),
            ("top_bar_topic_actions", v) => s.top_bar.topic_actions = parse_bool_pref(v),
            ("top_bar_undo_redo", v) => s.top_bar.undo_redo = parse_bool_pref(v),
            ("top_bar_text_style", v) => s.top_bar.text_style = parse_bool_pref(v),
            ("top_bar_text_size", v) => s.top_bar.text_size = parse_bool_pref(v),
            ("top_bar_text_align", v) => s.top_bar.text_align = parse_bool_pref(v),
            ("top_bar_link", v) => s.top_bar.link = parse_bool_pref(v),
            ("top_bar_fit", v) => s.top_bar.fit = parse_bool_pref(v),
            _ => {}
        }
    }
    s
}

pub fn format_settings(s: &Settings) -> String {
    let tb = &s.top_bar;
    let mut text = format!(
        "theme={}\ninspector={}\nvault_panel={}\n\
         top_bar_show_toolbar={}\ntop_bar_theme_button={}\ntop_bar_history={}\n\
         top_bar_view_modes={}\ntop_bar_topic_actions={}\ntop_bar_undo_redo={}\n\
         top_bar_text_style={}\ntop_bar_text_size={}\ntop_bar_text_align={}\n\
         top_bar_link={}\ntop_bar_fit={}\n",
        theme_name(s.theme),
        if s.inspector_open { "open" } else { "closed" },
        if s.vault_panel_open { "open" } else { "closed" },
        on_off(tb.show_toolbar),
        on_off(tb.theme_button),
        on_off(tb.history),
        on_off(tb.view_modes),
        on_off(tb.topic_actions),
        on_off(tb.undo_redo),
        on_off(tb.text_style),
        on_off(tb.text_size),
        on_off(tb.text_align),
        on_off(tb.link),
        on_off(tb.fit),
    );
    if let Some(v) = &s.vault {
        text.push_str(&format!("vault={}\n", v.display()));
    }
    text
}

impl Settings {
    pub fn load() -> Self {
        let Some(text) = path().and_then(|p| std::fs::read_to_string(p).ok()) else {
            return Self::default();
        };
        parse_settings(&text)
    }

    /// Best effort: a preference that can't be written is not worth an error.
    pub fn save(&self) {
        let Some(p) = path() else { return };
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(p, format_settings(self));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toolbar_config_defaults_and_helpers() {
        let mut tb = ToolbarConfig::default();
        assert!(tb.show_toolbar);
        assert!(tb.any_toolbar_items());
        tb.set_all(false);
        assert!(!tb.show_toolbar);
        assert!(!tb.theme_button);
        assert!(!tb.any_toolbar_items());
        tb.link = true;
        assert!(tb.any_toolbar_items());
        tb.set_all(true);
        assert_eq!(tb, ToolbarConfig::default());
    }

    #[test]
    fn settings_roundtrip_and_missing_keys_default_on() {
        let mut s = Settings::default();
        s.theme = UiTheme::Dark;
        s.inspector_open = false;
        s.vault_panel_open = true;
        s.top_bar.theme_button = false;
        s.top_bar.history = false;
        s.top_bar.text_size = false;
        s.top_bar.fit = false;

        let encoded = format_settings(&s);
        let decoded = parse_settings(&encoded);
        assert_eq!(decoded, s);

        let legacy = parse_settings("theme=light\ninspector=open\n");
        assert_eq!(legacy.theme, UiTheme::Light);
        assert_eq!(legacy.top_bar, ToolbarConfig::default());
    }
}
