//! Keyboard shortcuts and the clipboard.
//!
//! Map: Tab adds a subtopic, Shift+Tab adds a parent, Enter adds a sibling,
//! arrows move between topics. Outline: Tab/Shift+Tab indent and outdent,
//! Up/Down move through rows, Left/Right collapse and expand.

use eframe::egui::{self, Event, Key, Modifiers};

use crate::{canvas, App, Area, FormatAction, View};

/// Fallback title the text importer uses when pasted text has several
/// top-level lines; we paste those as separate topics.
const PASTE_WRAPPER: &str = "\u{1}pasted";

fn key(ctx: &egui::Context, m: Modifiers, k: Key) -> bool {
    ctx.input_mut(|i| i.consume_key(m, k))
}

const CMD_SHIFT: Modifiers = Modifiers { shift: true, ..Modifiers::COMMAND };

pub fn handle(app: &mut App, ctx: &egui::Context) {
    // Browser-style tab shortcuts are always active (commit any active edit first).
    let tab_nav = std::mem::take(&mut app.tab_nav);
    if !tab_nav.is_empty() {
        app.end_edit(ctx, true);
        for delta in tab_nav {
            if delta > 0 {
                app.next_tab(ctx);
            } else if delta < 0 {
                app.prev_tab(ctx);
            }
        }
        return;
    }
    if key(ctx, CMD_SHIFT, Key::T) {
        app.end_edit(ctx, true);
        app.reopen_closed_tab(ctx);
        return;
    }
    if key(ctx, Modifiers::COMMAND, Key::T) {
        app.end_edit(ctx, true);
        app.new_tab(ctx);
        return;
    }
    if key(ctx, Modifiers::COMMAND, Key::W) {
        app.end_edit(ctx, true);
        let idx = app.active_tab;
        app.request_close_tab(ctx, idx);
        return;
    }
    if key(ctx, Modifiers::COMMAND, Key::PageDown) {
        app.end_edit(ctx, true);
        app.next_tab(ctx);
        return;
    }
    if key(ctx, Modifiers::COMMAND, Key::PageUp) {
        app.end_edit(ctx, true);
        app.prev_tab(ctx);
        return;
    }

    // File and vault navigation shortcuts work even while typing.
    if key(ctx, CMD_SHIFT, Key::S) {
        app.save_as(ctx);
    }
    if key(ctx, Modifiers::COMMAND, Key::S) {
        app.save(ctx);
    }
    if key(ctx, CMD_SHIFT, Key::O) {
        app.open_vault_dialog(ctx);
    }
    if key(ctx, Modifiers::COMMAND, Key::O) {
        app.open_dialog(ctx);
        return;
    }
    if key(ctx, Modifiers::COMMAND, Key::N) {
        app.new_tab(ctx);
        return;
    }
    if key(ctx, CMD_SHIFT, Key::B) {
        app.show_vault_panel = !app.show_vault_panel;
    }
    if key(ctx, Modifiers::COMMAND, Key::P) {
        app.end_edit(ctx, true);
        app.vault.open_quick_switcher();
        return;
    }
    if key(ctx, Modifiers::COMMAND, Key::Comma) {
        app.end_edit(ctx, true);
        app.show_preferences = !app.show_preferences;
        return;
    }
    if key(ctx, Modifiers::COMMAND, Key::L) {
        app.end_edit(ctx, true);
        let sel = app.tab().selected.clone();
        app.vault.toggle_link_picker(sel);
        return;
    }
    if key(ctx, Modifiers::ALT, Key::ArrowLeft) {
        app.navigate_back(ctx);
        return;
    }
    if key(ctx, Modifiers::ALT, Key::ArrowRight) {
        app.navigate_forward(ctx);
        return;
    }

    // Check focus now, not last frame's value: a title edit that just ended
    // must not swallow the next key.
    if app.editing.is_some() || ctx.memory(|m| m.focused().is_some()) {
        return;
    }

    // Topic formatting shortcuts (check Ctrl+Shift combos before Ctrl-only).
    if key(ctx, CMD_SHIFT, Key::X) {
        app.apply_format_action(ctx, FormatAction::Strikethrough);
    }
    if key(ctx, CMD_SHIFT, Key::H) {
        app.apply_format_action(ctx, FormatAction::Highlight);
    }
    if key(ctx, Modifiers::COMMAND, Key::B) {
        app.apply_format_action(ctx, FormatAction::Bold);
    }
    if key(ctx, Modifiers::COMMAND, Key::I) {
        app.apply_format_action(ctx, FormatAction::Italic);
    }
    if key(ctx, Modifiers::COMMAND, Key::U) {
        app.apply_format_action(ctx, FormatAction::Underline);
    }
    if key(ctx, Modifiers::COMMAND, Key::Backtick) {
        app.apply_format_action(ctx, FormatAction::Code);
    }

    if key(ctx, CMD_SHIFT, Key::Z) || key(ctx, Modifiers::COMMAND, Key::Y) {
        app.redo(ctx);
    }
    if key(ctx, Modifiers::COMMAND, Key::Z) {
        app.undo(ctx);
    }
    if key(ctx, Modifiers::COMMAND, Key::Num0) {
        app.tab_mut().fit_pending = true;
    }
    if key(ctx, Modifiers::COMMAND, Key::Plus) || key(ctx, Modifiers::COMMAND, Key::Equals) {
        canvas::zoom_step(app, 1.2);
    }
    if key(ctx, Modifiers::COMMAND, Key::Minus) {
        canvas::zoom_step(app, 1.0 / 1.2);
    }
    for (k, view, area) in [
        (Key::Num1, View::Map, Area::Map),
        (Key::Num2, View::Both, Area::Outline),
        (Key::Num3, View::Outline, Area::Outline),
    ] {
        if key(ctx, Modifiers::COMMAND, k) {
            let tab = app.tab_mut();
            tab.view = view;
            tab.area = area;
            tab.reveal_map = true;
            tab.reveal_outline = true;
        }
    }

    // Clipboard (egui turns Ctrl+C/X/V into these events).
    let events: Vec<Event> = ctx.input(|i| i.events.clone());
    for e in &events {
        match e {
            Event::Copy => copy(app, ctx),
            Event::Cut => cut(app, ctx),
            Event::Paste(text) => paste_text(app, text),
            _ => {}
        }
    }

    handle_tabs(app, ctx);

    let sel = app.tab().selected.clone();
    if key(ctx, Modifiers::COMMAND, Key::Enter) {
        if let Some(link) = app.tab().ed.topic(&sel).and_then(|t| t.effective_link()) {
            app.follow_link(ctx, &link);
        }
        return;
    }
    if key(ctx, Modifiers::NONE, Key::Enter) {
        add_sibling(app);
    }
    if key(ctx, Modifiers::NONE, Key::Insert) {
        add_child(app);
    }
    if key(ctx, Modifiers::NONE, Key::Delete) || key(ctx, Modifiers::NONE, Key::Backspace) {
        delete(app);
    }
    if key(ctx, Modifiers::NONE, Key::F2) {
        let area = app.tab().area;
        app.begin_edit(sel.clone(), area, None);
        return;
    }
    if key(ctx, Modifiers::NONE, Key::Space) {
        toggle_fold(app);
    }
    if key(ctx, Modifiers::COMMAND, Key::A) {
        let all = app.tab().ed.root().visible_order().into_iter().map(|(id, _)| id).collect();
        app.select_many(all, false);
    }
    if key(ctx, Modifiers::NONE, Key::Escape) {
        if app.topic_drag.is_some() || app.outline_drag.is_some() {
            app.topic_drag = None;
            app.outline_drag = None;
        } else {
            app.tab_mut().multi.clear();
        }
    }

    // Move topics among siblings.
    if key(ctx, Modifiers::ALT, Key::ArrowUp) {
        app.tab_mut().ed.shift(&sel, -1);
    }
    if key(ctx, Modifiers::ALT, Key::ArrowDown) {
        app.tab_mut().ed.shift(&sel, 1);
    }

    match app.tab().area {
        Area::Map => map_arrows(app, ctx),
        Area::Outline => outline_arrows(app, ctx),
    }

    // Typing on a selected topic starts editing with what was typed.
    let typed: String = ctx.input(|i| {
        i.events
            .iter()
            .filter_map(|e| match e {
                Event::Text(t) if !t.trim().is_empty() => Some(t.clone()),
                _ => None,
            })
            .collect()
    });
    if !typed.is_empty() && !ctx.input(|i| i.modifiers.command) {
        let (sel, area) = (app.tab().selected.clone(), app.tab().area);
        app.begin_edit(sel, area, Some(typed));
    }
}

/// Applies Tab presses collected by the input hook (or by the title editor).
pub fn handle_tabs(app: &mut App, _ctx: &egui::Context) {
    let tabs = std::mem::take(&mut app.tabs);
    for m in tabs {
        let (sel, area) = (app.tab().selected.clone(), app.tab().area);
        match (area, m.shift) {
            (Area::Map, false) => add_child(app),
            (Area::Map, true) => {
                if let Some(id) = app.tab_mut().ed.add_parent(&sel, "Topic") {
                    app.begin_edit(id, Area::Map, None);
                }
            }
            (Area::Outline, false) => {
                app.tab_mut().ed.indent(&sel);
            }
            (Area::Outline, true) => {
                app.tab_mut().ed.outdent(&sel);
            }
        }
    }
}

fn map_arrows(app: &mut App, ctx: &egui::Context) {
    let dirs = [
        (Key::ArrowLeft, -1.0, 0.0),
        (Key::ArrowRight, 1.0, 0.0),
        (Key::ArrowUp, 0.0, -1.0),
        (Key::ArrowDown, 0.0, 1.0),
    ];
    for (k, dx, dy) in dirs {
        if key(ctx, Modifiers::NONE, k) {
            let layout = bw_core::layout::layout_sheet(app.tab().ed.sheet(), &canvas::EguiMeasure(ctx));
            if let Some(n) = layout.neighbour(&app.tab().selected, dx, dy) {
                let id = n.id.clone();
                app.select(id);
            }
        }
    }
}

fn outline_arrows(app: &mut App, ctx: &egui::Context) {
    let order = app.tab().ed.root().visible_order();
    let Some(pos) = order.iter().position(|(id, _)| *id == app.tab().selected) else { return };
    if key(ctx, Modifiers::NONE, Key::ArrowUp) && pos > 0 {
        app.select(order[pos - 1].0.clone());
    }
    if key(ctx, Modifiers::NONE, Key::ArrowDown) && pos + 1 < order.len() {
        app.select(order[pos + 1].0.clone());
    }
    let sel = app.tab().selected.clone();
    let (has_kids, collapsed) = app.tab().ed.topic(&sel).map(|t| (!t.children.is_empty(), t.collapsed)).unwrap_or_default();
    if key(ctx, Modifiers::NONE, Key::ArrowLeft) {
        if has_kids && !collapsed {
            app.set_collapsed(&sel, true);
        } else if let Some((p, _)) = app.tab().ed.root().parent_of(&sel) {
            app.select(p);
        }
    }
    if key(ctx, Modifiers::NONE, Key::ArrowRight) && has_kids {
        if collapsed {
            app.set_collapsed(&sel, false);
        } else if let Some(c) = app.tab().ed.topic(&sel).and_then(|t| t.children.first()) {
            let id = c.id.clone();
            app.select(id);
        }
    }
}

pub fn add_child(app: &mut App) {
    let (sel, area) = (app.tab().selected.clone(), app.tab().area);
    if let Some(id) = app.tab_mut().ed.add_child(&sel, "Topic") {
        app.begin_edit(id, area, None);
    }
}

pub fn add_sibling(app: &mut App) {
    let (sel, area) = (app.tab().selected.clone(), app.tab().area);
    if let Some(id) = app.tab_mut().ed.add_sibling(&sel, "Topic") {
        app.begin_edit(id, area, None);
    }
}

/// Deletes every selected topic (the central topic stays).
pub fn delete(app: &mut App) {
    let sel = app.selection();
    if let Some(next) = app.tab_mut().ed.delete_many(&sel) {
        app.select(next);
    }
}

/// Folds the selected topics, or unfolds them if they are all folded.
pub fn toggle_fold(app: &mut App) {
    let sel = app.selection();
    let all_folded = sel
        .iter()
        .filter_map(|id| app.tab().ed.topic(id))
        .filter(|t| !t.children.is_empty())
        .all(|t| t.collapsed);
    app.set_collapsed_many(&sel, !all_folded);
    // Topics hidden inside a folded one can't stay selected.
    let visible: Vec<_> = {
        let ed = &app.tab().ed;
        sel.iter()
            .filter(|s| !sel.iter().any(|o| o != *s && ed.topic(o).is_some_and(|t| t.collapsed && t.contains(s))))
            .cloned()
            .collect()
    };
    if visible.len() != sel.len() {
        app.select_many(visible, false);
    }
}

pub fn copy(app: &mut App, ctx: &egui::Context) {
    let sel = app.tab().selected.clone();
    if let Some(t) = app.tab().ed.topic(&sel) {
        let t = t.clone();
        // Also put an indented outline on the system clipboard for other apps.
        ctx.copy_text(bw_core::io::text::export(&t));
        app.clipboard = Some(t);
    }
}

pub fn cut(app: &mut App, ctx: &egui::Context) {
    let (sel, root_id) = (app.tab().selected.clone(), app.tab().ed.root().id.clone());
    if sel == root_id {
        return;
    }
    // Only the main selected topic is copied, so only it is removed.
    copy(app, ctx);
    if let Some(next) = app.tab_mut().ed.delete(&sel) {
        app.select(next);
    }
}

pub fn paste(app: &mut App) {
    let Some(t) = app.clipboard.clone() else { return };
    let sel = app.tab().selected.clone();
    if let Some(id) = app.tab_mut().ed.paste(&sel, &t) {
        app.select(id);
    }
}

/// Pastes our own copied topic if the clipboard still holds it, otherwise
/// turns pasted text into topics. Markdown (anything with `#` headings) is
/// read like an opened `.md` file, so headings nest and paragraphs become
/// notes; other text is one topic per line, indentation = nesting.
///
/// Pasting a whole Markdown map (one `#` heading) into an empty map replaces
/// the placeholder central topic instead of nesting under it.
fn paste_text(app: &mut App, text: &str) {
    if let Some(t) = &app.clipboard {
        if bw_core::io::text::export(t).trim() == text.trim() {
            paste(app);
            return;
        }
    }
    let text = text.trim_start_matches('\u{feff}');
    if text.trim().is_empty() {
        return;
    }
    let is_md = bw_core::io::markdown::looks_like_markdown(text);
    let tree = if is_md {
        bw_core::io::markdown::import(text, PASTE_WRAPPER)
    } else {
        bw_core::io::text::import(text, PASTE_WRAPPER)
    };
    if is_md && tree.title != PASTE_WRAPPER && app.tab().ed.root().children.is_empty() {
        let id = app.tab_mut().ed.replace_root(&tree);
        app.select(id);
        app.tab_mut().fit_pending = true;
        return;
    }
    let parts = if tree.title == PASTE_WRAPPER { tree.children } else { vec![tree] };
    let parent = app.tab().selected.clone();
    let mut last = None;
    for p in &parts {
        last = app.tab_mut().ed.paste(&parent, p);
    }
    if let Some(id) = last {
        app.select(id);
    }
}
