//! A few remembered preferences, kept in a small text file:
//! `%APPDATA%\Branchwork\settings.txt` or `~/.config/branchwork/settings.txt`.

use std::path::PathBuf;

use bw_core::model::{Document, EdgeStyle, LayoutKind};
use bw_core::theme;

use crate::View;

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
    pub indent_actions: bool,
    pub reorder_actions: bool,
    pub fold_layers: bool,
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
            indent_actions: true,
            reorder_actions: true,
            fold_layers: true,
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
            || self.indent_actions
            || self.reorder_actions
            || self.fold_layers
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
        self.indent_actions = on;
        self.reorder_actions = on;
        self.fold_layers = on;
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
    pub save_fold_state: bool,
    /// Number of visible layers when opening/creating maps (`None` = all layers,
    /// `Some(1)` = central topic only, `Some(2)` = + main topics, etc.).
    pub default_map_layers: Option<usize>,
    pub default_view: View,
    pub auto_fit_on_open: bool,
    pub default_layout: LayoutKind,
    pub default_map_theme: String,
    pub default_edge_style: EdgeStyle,
    pub vault: Option<PathBuf>,
    pub top_bar: ToolbarConfig,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: UiTheme::System,
            inspector_open: true,
            vault_panel_open: false,
            save_fold_state: false,
            default_map_layers: None,
            default_view: View::Map,
            auto_fit_on_open: true,
            default_layout: LayoutKind::default(),
            default_map_theme: theme::DEFAULT_THEME.to_string(),
            default_edge_style: EdgeStyle::default(),
            vault: None,
            top_bar: ToolbarConfig::default(),
        }
    }
}

impl Settings {
    /// Applies document-level defaults (layout, map theme, line style, and
    /// default visible layers) to a newly created blank document.
    pub fn apply_to_new_doc(&self, doc: &mut Document) {
        for sheet in &mut doc.sheets {
            sheet.layout = self.default_layout;
            sheet.theme = self.default_map_theme.clone();
            sheet.edge_style = self.default_edge_style;
        }
        doc.apply_max_visible_layers(self.default_map_layers);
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

fn parse_view(v: &str) -> Option<View> {
    match v {
        "map" => Some(View::Map),
        "split" | "both" => Some(View::Both),
        "outline" => Some(View::Outline),
        _ => None,
    }
}

fn view_name(v: View) -> &'static str {
    match v {
        View::Map => "map",
        View::Both => "split",
        View::Outline => "outline",
    }
}

fn parse_layout(v: &str) -> Option<LayoutKind> {
    match v {
        "mind_map" => Some(LayoutKind::MindMap),
        "logic" => Some(LayoutKind::Logic),
        "tree" => Some(LayoutKind::Tree),
        "timeline_down" => Some(LayoutKind::TimelineDown),
        "timeline_across" => Some(LayoutKind::TimelineAcross),
        _ => None,
    }
}

fn layout_name(l: LayoutKind) -> &'static str {
    match l {
        LayoutKind::MindMap => "mind_map",
        LayoutKind::Logic => "logic",
        LayoutKind::Tree => "tree",
        LayoutKind::TimelineDown => "timeline_down",
        LayoutKind::TimelineAcross => "timeline_across",
    }
}

fn parse_edge_style(v: &str) -> Option<EdgeStyle> {
    match v {
        "curved" => Some(EdgeStyle::Curved),
        "straight" => Some(EdgeStyle::Straight),
        "elbow" => Some(EdgeStyle::Elbow),
        _ => None,
    }
}

fn edge_style_name(e: EdgeStyle) -> &'static str {
    match e {
        EdgeStyle::Curved => "curved",
        EdgeStyle::Straight => "straight",
        EdgeStyle::Elbow => "elbow",
    }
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
            ("save_fold_state", v) => s.save_fold_state = parse_bool_pref(v),
            ("default_map_layers", "all" | "" | "0") => s.default_map_layers = None,
            ("default_map_layers", v) => {
                if let Ok(n) = v.parse::<usize>() {
                    s.default_map_layers = Some(n.clamp(1, 10));
                }
            }
            ("default_view", v) => {
                if let Some(view) = parse_view(v) {
                    s.default_view = view;
                }
            }
            ("auto_fit_on_open", v) => s.auto_fit_on_open = parse_bool_pref(v),
            ("default_layout", v) => {
                if let Some(layout) = parse_layout(v) {
                    s.default_layout = layout;
                }
            }
            ("default_map_theme", v) => {
                if let Some(name) = theme::canonical_name(v) {
                    s.default_map_theme = name.to_string();
                }
            }
            ("default_edge_style", v) => {
                if let Some(edge) = parse_edge_style(v) {
                    s.default_edge_style = edge;
                }
            }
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
            ("top_bar_indent_actions", v) => s.top_bar.indent_actions = parse_bool_pref(v),
            ("top_bar_reorder_actions", v) => s.top_bar.reorder_actions = parse_bool_pref(v),
            ("top_bar_fold_layers", v) => s.top_bar.fold_layers = parse_bool_pref(v),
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
    let layers = match s.default_map_layers {
        Some(n) => n.to_string(),
        None => "all".to_string(),
    };
    let mut text = format!(
        "theme={}\ninspector={}\nvault_panel={}\nsave_fold_state={}\n\
         default_map_layers={}\ndefault_view={}\nauto_fit_on_open={}\n\
         default_layout={}\ndefault_map_theme={}\ndefault_edge_style={}\n\
         top_bar_show_toolbar={}\ntop_bar_theme_button={}\ntop_bar_history={}\n\
         top_bar_view_modes={}\ntop_bar_topic_actions={}\ntop_bar_indent_actions={}\ntop_bar_reorder_actions={}\ntop_bar_fold_layers={}\ntop_bar_undo_redo={}\n\
         top_bar_text_style={}\ntop_bar_text_size={}\ntop_bar_text_align={}\n\
         top_bar_link={}\ntop_bar_fit={}\n",
        theme_name(s.theme),
        if s.inspector_open { "open" } else { "closed" },
        if s.vault_panel_open { "open" } else { "closed" },
        on_off(s.save_fold_state),
        layers,
        view_name(s.default_view),
        on_off(s.auto_fit_on_open),
        layout_name(s.default_layout),
        s.default_map_theme,
        edge_style_name(s.default_edge_style),
        on_off(tb.show_toolbar),
        on_off(tb.theme_button),
        on_off(tb.history),
        on_off(tb.view_modes),
        on_off(tb.topic_actions),
        on_off(tb.indent_actions),
        on_off(tb.reorder_actions),
        on_off(tb.fold_layers),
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
        assert!(!s.save_fold_state);
        s.theme = UiTheme::Dark;
        s.inspector_open = false;
        s.vault_panel_open = true;
        s.save_fold_state = true;
        s.default_map_layers = Some(2);
        s.default_view = View::Both;
        s.auto_fit_on_open = false;
        s.default_layout = LayoutKind::Tree;
        s.default_map_theme = "Midnight".to_string();
        s.default_edge_style = EdgeStyle::Elbow;
        s.top_bar.theme_button = false;
        s.top_bar.history = false;
        s.top_bar.indent_actions = false;
        s.top_bar.reorder_actions = false;
        s.top_bar.fold_layers = false;
        s.top_bar.text_size = false;
        s.top_bar.fit = false;

        let encoded = format_settings(&s);
        let decoded = parse_settings(&encoded);
        assert_eq!(decoded, s);

        let legacy = parse_settings("theme=light\ninspector=open\n");
        assert_eq!(legacy.theme, UiTheme::Light);
        assert!(!legacy.save_fold_state);
        assert_eq!(legacy.default_map_layers, None);
        assert_eq!(legacy.default_view, View::Map);
        assert!(legacy.auto_fit_on_open);
        assert_eq!(legacy.default_layout, LayoutKind::MindMap);
        assert_eq!(legacy.top_bar, ToolbarConfig::default());
    }
}
