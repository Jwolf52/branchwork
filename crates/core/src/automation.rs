//! Tools for driving the editor from outside the app (the MCP server).
//!
//! Each tool takes JSON arguments and returns JSON (or a PNG). Every tool
//! that changes the map runs as one [`Editor::transaction`]: it either
//! applies completely as a single undo step, or fails and changes nothing.
//!
//! Tools that need the window (selection, files) live in the app; this
//! module has everything that only needs the document.

use serde_json::{json, Map, Value};

use crate::commands::Editor;
use crate::model::{BubbleShape, Color, Document, EdgeStyle, LayoutKind, Sheet, TextAlign, Topic, TopicId, TopicStyle};
use crate::theme::{self, THEME_NAMES};

/// What a tool returns.
pub enum Output {
    Json(Value),
    /// A PNG image, with a line of text to go with it.
    Png { data: Vec<u8>, note: String },
}

type R = Result<Output, String>;

// ---- names ------------------------------------------------------------------

const LAYOUTS: [(LayoutKind, &str); 5] = [
    (LayoutKind::MindMap, "mind_map"),
    (LayoutKind::Logic, "logic_chart"),
    (LayoutKind::Tree, "tree"),
    (LayoutKind::TimelineDown, "timeline_down"),
    (LayoutKind::TimelineAcross, "timeline_across"),
];

const SHAPES: [(BubbleShape, &str); 9] = [
    (BubbleShape::Rounded, "rounded"),
    (BubbleShape::Rectangle, "rectangle"),
    (BubbleShape::Capsule, "capsule"),
    (BubbleShape::Ellipse, "ellipse"),
    (BubbleShape::Diamond, "diamond"),
    (BubbleShape::Hexagon, "hexagon"),
    (BubbleShape::Double, "double"),
    (BubbleShape::Underline, "underline"),
    (BubbleShape::TextOnly, "text_only"),
];

const EDGES: [(EdgeStyle, &str); 3] =
    [(EdgeStyle::Curved, "curved"), (EdgeStyle::Straight, "straight"), (EdgeStyle::Elbow, "elbow")];

const ALIGNS: [(TextAlign, &str); 3] =
    [(TextAlign::Left, "left"), (TextAlign::Center, "center"), (TextAlign::Right, "right")];

fn name_of<T: PartialEq + Copy>(table: &[(T, &'static str)], v: T) -> &'static str {
    table.iter().find(|(k, _)| *k == v).map(|(_, n)| *n).unwrap_or("?")
}

fn parse_name<T: Copy>(table: &[(T, &'static str)], what: &str, s: &str) -> Result<T, String> {
    table.iter().find(|(_, n)| n.eq_ignore_ascii_case(s)).map(|(k, _)| *k).ok_or_else(|| {
        let all: Vec<&str> = table.iter().map(|(_, n)| *n).collect();
        format!("unknown {what} {s:?}; use one of: {}", all.join(", "))
    })
}

fn names<T>(table: &[(T, &'static str)]) -> Vec<&'static str> {
    table.iter().map(|(_, n)| *n).collect()
}

/// An enum list that also allows null (to clear a style field).
fn nullable(v: Vec<&'static str>) -> Value {
    let mut a: Vec<Value> = v.into_iter().map(Value::from).collect();
    a.push(Value::Null);
    Value::Array(a)
}

fn theme_names() -> Vec<&'static str> {
    THEME_NAMES.to_vec()
}

fn parse_theme(s: &str) -> Result<&'static str, String> {
    theme::canonical_name(s)
        .ok_or_else(|| format!("unknown theme {s:?}; use one of: {}", theme_names().join(", ")))
}

// ---- tool list ----------------------------------------------------------------

/// MCP tool definitions for the tools in this module.
pub fn tools() -> Vec<Value> {
    let sheet = json!({"type": "integer", "minimum": 0, "description": "Sheet index (0-based). Default: the sheet shown in the app."});
    let ids = json!({"type": "array", "items": {"type": "string"}, "minItems": 1});
    let style = json!({
        "type": "object",
        "description": "Per-topic style overrides. Give only the fields to change; null clears a field back to the theme's look.",
        "properties": {
            "fill": {"type": ["string", "null"], "description": "Bubble fill, #rrggbb or #rrggbbaa"},
            "border": {"type": ["string", "null"], "description": "Bubble outline colour"},
            "text_color": {"type": ["string", "null"]},
            "font_size": {"type": ["number", "null"], "minimum": 6, "maximum": 96},
            "bold": {"type": ["boolean", "null"]},
            "italic": {"type": ["boolean", "null"]},
            "underline": {"type": ["boolean", "null"]},
            "strikethrough": {"type": ["boolean", "null"]},
            "text_align": {"type": ["string", "null"], "enum": nullable(names(&ALIGNS))},
            "max_width": {"type": ["number", "null"], "minimum": 40, "maximum": 2000, "description": "Per-topic wrap width in map units"},
            "shape": {"type": ["string", "null"], "enum": nullable(names(&SHAPES))},
            "line_style": {"type": ["string", "null"], "enum": nullable(names(&EDGES)), "description": "Style of the lines from this topic to its children"},
            "line_color": {"type": ["string", "null"], "description": "Colour of this topic's branch: the line into it and every line below it. Set it on the central topic to recolour the whole map."}
        },
        "additionalProperties": false
    });
    let topic_spec = json!({
        "type": "object",
        "required": ["title"],
        "properties": {
            "title": {"type": "string"},
            "notes": {"type": "string"},
            "link": {"type": "string", "description": "Optional link to another map (e.g. \"[[Other Map]]\" or \"other.md\") or external URL"},
            "labels": {"type": "array", "items": {"type": "string"}},
            "collapsed": {"type": "boolean"},
            "style": style,
            "children": {"type": "array", "items": {"type": "object"}, "description": "Subtopics, same shape as this object (nest as deep as needed)"}
        }
    });
    vec![
        json!({
            "name": "get_document",
            "description": "Overview of the open map: its sheets (with layout, theme and topic count), which sheet is shown, undo/redo state, the open file, unsaved changes, and the topics selected in the app. Also lists the available layouts, themes, bubble shapes and line styles. Call this first.",
            "inputSchema": {"type": "object", "properties": {}},
            "annotations": {"readOnlyHint": true}
        }),
        json!({
            "name": "get_map",
            "description": "The topic tree of a sheet as JSON: each topic's id, title, notes, labels, collapsed state, style overrides and children. Use the ids with the editing tools.",
            "inputSchema": {"type": "object", "properties": {
                "sheet": sheet,
                "topic_id": {"type": "string", "description": "Start from this topic instead of the central topic"},
                "depth": {"type": "integer", "minimum": 0, "description": "Levels of subtopics to include. Deeper topics are summarised as children_count. Default: all."}
            }},
            "annotations": {"readOnlyHint": true}
        }),
        json!({
            "name": "find_topics",
            "description": "Finds topics whose title, notes or labels contain some text (case-insensitive). Returns their ids and the titles on the path from the central topic.",
            "inputSchema": {"type": "object", "required": ["query"], "properties": {
                "query": {"type": "string"},
                "sheet": sheet,
                "all_sheets": {"type": "boolean", "description": "Search every sheet. Default false."}
            }},
            "annotations": {"readOnlyHint": true}
        }),
        json!({
            "name": "render_preview",
            "description": "A PNG picture of a sheet as it looks in the app, to check the result of edits.",
            "inputSchema": {"type": "object", "properties": {
                "sheet": sheet,
                "max_size": {"type": "integer", "minimum": 200, "maximum": 4000, "description": "Longest side in pixels. Default 1600."}
            }},
            "annotations": {"readOnlyHint": true}
        }),
        json!({
            "name": "add_topics",
            "description": "Adds topics, each with optional notes, labels, style and nested children, under a parent topic. One undo step. Returns the new ids.",
            "inputSchema": {"type": "object", "required": ["topics"], "properties": {
                "parent_id": {"type": "string", "description": "Default: the central topic"},
                "topics": {"type": "array", "minItems": 1, "items": topic_spec},
                "index": {"type": "integer", "minimum": 0, "description": "Position among the parent's children. Default: after the last one."},
                "sheet": sheet
            }}
        }),
        json!({
            "name": "update_topics",
            "description": "Changes the title, notes, labels, collapsed state or style of one or more topics. One undo step for the whole batch.",
            "inputSchema": {"type": "object", "required": ["updates"], "properties": {
                "updates": {"type": "array", "minItems": 1, "items": {"type": "object", "required": ["id"], "properties": {
                    "id": {"type": "string"},
                    "title": {"type": "string"},
                    "notes": {"type": ["string", "null"], "description": "Empty string or null removes the notes"},
                    "link": {"type": ["string", "null"], "description": "Link to another map (\"[[Other Map]]\", \"other.md\") or URL; empty/null removes it"},
                    "labels": {"type": "array", "items": {"type": "string"}, "description": "Replaces all labels"},
                    "collapsed": {"type": "boolean", "description": "Fold or unfold the topic's branch"},
                    "style": style,
                    "clear_style": {"type": "boolean", "description": "Remove every style override first"}
                }}},
                "sheet": sheet
            }}
        }),
        json!({
            "name": "move_topics",
            "description": "Moves topics (with their subtopics) under another parent, or to a new position under the same parent. One undo step.",
            "inputSchema": {"type": "object", "required": ["ids", "parent_id"], "properties": {
                "ids": ids,
                "parent_id": {"type": "string"},
                "index": {"type": "integer", "minimum": 0, "description": "Position among the new parent's children, counted after the moved topics are taken out. Default: at the end."},
                "sheet": sheet
            }}
        }),
        json!({
            "name": "delete_topics",
            "description": "Deletes topics and everything below them. The central topic cannot be deleted. One undo step.",
            "inputSchema": {"type": "object", "required": ["ids"], "properties": {"ids": ids, "sheet": sheet}},
            "annotations": {"destructiveHint": true}
        }),
        json!({
            "name": "import_outline",
            "description": "Turns a Markdown outline (# headings and nested - lists; paragraphs become notes) or indented plain text into topics. Adds them under parent_id, or with replace=true replaces the whole sheet's tree (the central topic keeps its style). One undo step.",
            "inputSchema": {"type": "object", "required": ["text"], "properties": {
                "text": {"type": "string"},
                "format": {"type": "string", "enum": ["markdown", "text"], "description": "Default markdown"},
                "parent_id": {"type": "string", "description": "Default: the central topic"},
                "replace": {"type": "boolean", "description": "Replace the sheet's whole tree. Default false."},
                "sheet": sheet
            }},
            "annotations": {"destructiveHint": true}
        }),
        json!({
            "name": "update_sheet",
            "description": "Changes a sheet's title, layout, theme or default line style. One undo step.",
            "inputSchema": {"type": "object", "properties": {
                "sheet": sheet,
                "title": {"type": "string"},
                "layout": {"type": "string", "enum": names(&LAYOUTS)},
                "theme": {"type": "string", "enum": theme_names()},
                "line_style": {"type": "string", "enum": names(&EDGES)}
            }}
        }),
        json!({
            "name": "add_sheet",
            "description": "Adds a sheet with a central topic and shows it in the app. One undo step. Returns its index and central topic id.",
            "inputSchema": {"type": "object", "properties": {
                "title": {"type": "string"},
                "central_topic": {"type": "string", "description": "Title of the central topic. Default \"Central Topic\"."},
                "layout": {"type": "string", "enum": names(&LAYOUTS)},
                "theme": {"type": "string", "enum": theme_names()}
            }}
        }),
        json!({
            "name": "delete_sheet",
            "description": "Deletes a sheet. The last sheet cannot be deleted. One undo step.",
            "inputSchema": {"type": "object", "required": ["sheet"], "properties": {"sheet": sheet}},
            "annotations": {"destructiveHint": true}
        }),
        json!({
            "name": "show_sheet",
            "description": "Shows a sheet in the app, making it the default sheet for the other tools. Not an edit.",
            "inputSchema": {"type": "object", "required": ["sheet"], "properties": {"sheet": sheet}}
        }),
        json!({
            "name": "undo",
            "description": "Undoes the last change, whether made by an agent or by hand in the app.",
            "inputSchema": {"type": "object", "properties": {"steps": {"type": "integer", "minimum": 1, "maximum": 50, "description": "Default 1"}}}
        }),
        json!({
            "name": "redo",
            "description": "Redoes changes that were undone.",
            "inputSchema": {"type": "object", "properties": {"steps": {"type": "integer", "minimum": 1, "maximum": 50, "description": "Default 1"}}}
        }),
    ]
}

// ---- dispatch ---------------------------------------------------------------

/// Runs a tool from [`tools`]. `None` if the name is not one of them.
pub fn call(ed: &mut Editor, name: &str, args: &Value) -> Option<R> {
    let empty = Map::new();
    let a = args.as_object().unwrap_or(&empty);
    Some(match name {
        "get_document" => get_document(ed),
        "get_map" => get_map(ed, a),
        "find_topics" => find_topics(ed, a),
        "render_preview" => render_preview(ed, a),
        "add_topics" => add_topics(ed, a),
        "update_topics" => update_topics(ed, a),
        "move_topics" => move_topics(ed, a),
        "delete_topics" => delete_topics(ed, a),
        "import_outline" => import_outline(ed, a),
        "update_sheet" => update_sheet(ed, a),
        "add_sheet" => add_sheet(ed, a),
        "delete_sheet" => delete_sheet(ed, a),
        "show_sheet" => show_sheet(ed, a),
        "undo" => history(ed, a, true),
        "redo" => history(ed, a, false),
        _ => return None,
    })
}

type Args = Map<String, Value>;

fn opt_str<'a>(a: &'a Args, k: &str) -> Result<Option<&'a str>, String> {
    match a.get(k) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s)),
        Some(_) => Err(format!("{k} must be a string")),
    }
}

fn req_str<'a>(a: &'a Args, k: &str) -> Result<&'a str, String> {
    opt_str(a, k)?.ok_or_else(|| format!("{k} is required"))
}

fn opt_uint(a: &Args, k: &str) -> Result<Option<usize>, String> {
    match a.get(k) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v.as_u64().map(|n| Some(n as usize)).ok_or_else(|| format!("{k} must be a whole number ≥ 0")),
    }
}

fn opt_bool(a: &Args, k: &str) -> Result<Option<bool>, String> {
    match a.get(k) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(b)) => Ok(Some(*b)),
        Some(_) => Err(format!("{k} must be true or false")),
    }
}

fn str_list(a: &Args, k: &str) -> Result<Option<Vec<String>>, String> {
    match a.get(k) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Array(v)) => v
            .iter()
            .map(|x| x.as_str().map(str::to_string).ok_or_else(|| format!("{k} must be a list of strings")))
            .collect::<Result<Vec<_>, _>>()
            .map(Some),
        Some(_) => Err(format!("{k} must be a list of strings")),
    }
}

fn sheet_index(a: &Args, doc: &Document, active: usize) -> Result<usize, String> {
    match opt_uint(a, "sheet")? {
        None => Ok(active),
        Some(i) if i < doc.sheets.len() => Ok(i),
        Some(i) => Err(format!("there is no sheet {i}; sheets are numbered 0 to {}", doc.sheets.len() - 1)),
    }
}

fn no_topic(id: &str) -> String {
    format!("no topic with id {id:?} on this sheet (ids come from get_map or find_topics)")
}

// ---- JSON views ---------------------------------------------------------------

fn style_json(s: &TopicStyle) -> Value {
    let mut m = Map::new();
    let mut put = |k: &str, v: Value| {
        m.insert(k.into(), v);
    };
    if let Some(c) = s.fill {
        put("fill", color_json(c));
    }
    if let Some(c) = s.border {
        put("border", color_json(c));
    }
    if let Some(c) = s.text_color {
        put("text_color", color_json(c));
    }
    if let Some(v) = s.font_size {
        put("font_size", json!(v));
    }
    if let Some(v) = s.bold {
        put("bold", json!(v));
    }
    if let Some(v) = s.italic {
        put("italic", json!(v));
    }
    if let Some(v) = s.underline {
        put("underline", json!(v));
    }
    if let Some(v) = s.strikethrough {
        put("strikethrough", json!(v));
    }
    if let Some(v) = s.text_align {
        put("text_align", json!(name_of(&ALIGNS, v)));
    }
    if let Some(v) = s.max_width {
        put("max_width", json!(v));
    }
    if let Some(v) = s.shape {
        put("shape", json!(name_of(&SHAPES, v)));
    }
    if let Some(v) = s.line_style {
        put("line_style", json!(name_of(&EDGES, v)));
    }
    if let Some(c) = s.line_color {
        put("line_color", color_json(c));
    }
    Value::Object(m)
}

fn color_json(c: Color) -> Value {
    if c.a == 255 {
        json!(c.to_hex())
    } else {
        json!(format!("{}{:02x}", c.to_hex(), c.a))
    }
}

fn topic_json(t: &Topic, depth: Option<usize>) -> Value {
    let mut m = Map::new();
    m.insert("id".into(), json!(t.id));
    m.insert("title".into(), json!(t.title));
    if let Some(n) = &t.notes {
        m.insert("notes".into(), json!(n));
    }
    if let Some(l) = &t.link {
        m.insert("link".into(), json!(l));
    }
    if !t.labels.is_empty() {
        m.insert("labels".into(), json!(t.labels));
    }
    if t.collapsed {
        m.insert("collapsed".into(), json!(true));
    }
    if !t.style.is_empty() {
        m.insert("style".into(), style_json(&t.style));
    }
    if !t.children.is_empty() {
        match depth {
            Some(0) => {
                m.insert("children_count".into(), json!(t.children.len()));
            }
            _ => {
                let d = depth.map(|d| d - 1);
                m.insert("children".into(), Value::Array(t.children.iter().map(|c| topic_json(c, d)).collect()));
            }
        }
    }
    Value::Object(m)
}

/// Ids and titles only, for reporting what was created.
fn created_json(t: &Topic) -> Value {
    let mut v = json!({"id": t.id, "title": t.title});
    if !t.children.is_empty() {
        v["children"] = Value::Array(t.children.iter().map(created_json).collect());
    }
    v
}

fn sheet_json(i: usize, s: &Sheet, active: usize) -> Value {
    json!({
        "index": i,
        "title": s.title,
        "shown": i == active,
        "layout": name_of(&LAYOUTS, s.layout),
        "theme": s.theme,
        "line_style": name_of(&EDGES, s.edge_style),
        "central_topic": {"id": s.root.id, "title": s.root.title},
        "topic_count": s.root.count(),
    })
}

// ---- parsing topic specs and styles ---------------------------------------------

fn parse_color(k: &str, v: &Value) -> Result<Color, String> {
    v.as_str()
        .and_then(Color::from_hex)
        .ok_or_else(|| format!("{k} must be a colour like \"#3366cc\" (or #rrggbbaa)"))
}

/// Applies a style patch: present keys are set, null keys are cleared.
fn apply_style(s: &mut TopicStyle, patch: &Value) -> Result<(), String> {
    let obj = patch.as_object().ok_or("style must be an object")?;
    for (k, v) in obj {
        let null = v.is_null();
        match k.as_str() {
            "fill" => s.fill = if null { None } else { Some(parse_color(k, v)?) },
            "border" => s.border = if null { None } else { Some(parse_color(k, v)?) },
            "text_color" => s.text_color = if null { None } else { Some(parse_color(k, v)?) },
            "line_color" => s.line_color = if null { None } else { Some(parse_color(k, v)?) },
            "font_size" => {
                s.font_size = if null {
                    None
                } else {
                    let n = v.as_f64().ok_or("font_size must be a number")?;
                    if !(6.0..=96.0).contains(&n) {
                        return Err("font_size must be between 6 and 96".into());
                    }
                    Some(n as f32)
                }
            }
            "bold" => s.bold = if null { None } else { Some(v.as_bool().ok_or("bold must be true or false")?) },
            "italic" => {
                s.italic = if null { None } else { Some(v.as_bool().ok_or("italic must be true or false")?) }
            }
            "underline" => {
                s.underline = if null { None } else { Some(v.as_bool().ok_or("underline must be true or false")?) }
            }
            "strikethrough" => {
                s.strikethrough =
                    if null { None } else { Some(v.as_bool().ok_or("strikethrough must be true or false")?) }
            }
            "text_align" => {
                s.text_align = if null {
                    None
                } else {
                    Some(parse_name(&ALIGNS, "text_align", v.as_str().ok_or("text_align must be a string")?)?)
                }
            }
            "max_width" => {
                s.max_width = if null {
                    None
                } else {
                    let n = v.as_f64().ok_or("max_width must be a number")?;
                    if !(40.0..=2000.0).contains(&n) {
                        return Err("max_width must be between 40 and 2000".into());
                    }
                    Some(n as f32)
                }
            }
            "shape" => {
                s.shape = if null {
                    None
                } else {
                    Some(parse_name(&SHAPES, "shape", v.as_str().ok_or("shape must be a string")?)?)
                }
            }
            "line_style" => {
                s.line_style = if null {
                    None
                } else {
                    Some(parse_name(&EDGES, "line_style", v.as_str().ok_or("line_style must be a string")?)?)
                }
            }
            other => {
                return Err(format!(
                    "unknown style field {other:?}; use fill, border, text_color, font_size, bold, italic, underline, strikethrough, text_align, max_width, shape, line_style or line_color"
                ))
            }
        }
    }
    Ok(())
}

fn build_topic(spec: &Value) -> Result<Topic, String> {
    let a = spec.as_object().ok_or("each topic must be an object with at least a title")?;
    let title = req_str(a, "title")?;
    let mut t = Topic::new(title);
    if let Some(n) = opt_str(a, "notes")? {
        t.notes = (!n.trim().is_empty()).then(|| n.to_string());
    }
    if let Some(l) = opt_str(a, "link")? {
        t.link = (!l.trim().is_empty()).then(|| l.trim().to_string());
    }
    if let Some(l) = str_list(a, "labels")? {
        t.labels = clean_labels(l);
    }
    if let Some(c) = opt_bool(a, "collapsed")? {
        t.collapsed = c;
    }
    if let Some(s) = a.get("style").filter(|v| !v.is_null()) {
        apply_style(&mut t.style, s)?;
    }
    match a.get("children") {
        None | Some(Value::Null) => {}
        Some(Value::Array(kids)) => {
            t.children = kids.iter().map(build_topic).collect::<Result<_, _>>()?;
        }
        Some(_) => return Err("children must be a list of topics".into()),
    }
    for k in a.keys() {
        if !["title", "notes", "link", "labels", "collapsed", "style", "children"].contains(&k.as_str()) {
            return Err(format!("unknown topic field {k:?}"));
        }
    }
    Ok(t)
}

fn clean_labels(l: Vec<String>) -> Vec<String> {
    l.into_iter().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect()
}

/// Removes topics (not the root, nothing twice, nothing inside another one
/// in the list) and returns them in list order.
fn take_topics(root: &mut Topic, ids: &[TopicId]) -> Result<Vec<Topic>, String> {
    for id in ids {
        if *id == root.id {
            return Err("the central topic cannot be moved or deleted".into());
        }
        if root.find(id).is_none() {
            return Err(no_topic(id));
        }
    }
    let mut tops: Vec<TopicId> = Vec::new();
    for id in ids {
        let inside_other = ids.iter().any(|o| o != id && root.find(o).is_some_and(|t| t.contains(id)));
        if !inside_other && !tops.contains(id) {
            tops.push(id.clone());
        }
    }
    let mut out = Vec::new();
    for id in &tops {
        let (p, i) = root.parent_of(id).expect("checked above");
        out.push(root.find_mut(&p).unwrap().children.remove(i));
    }
    Ok(out)
}

fn ids_arg(a: &Args) -> Result<Vec<TopicId>, String> {
    let ids = str_list(a, "ids")?.ok_or("ids is required")?;
    if ids.is_empty() {
        return Err("ids must list at least one topic".into());
    }
    Ok(ids)
}

// ---- read tools -------------------------------------------------------------------

fn get_document(ed: &Editor) -> R {
    Ok(Output::Json(json!({
        "sheets": ed.doc.sheets.iter().enumerate().map(|(i, s)| sheet_json(i, s, ed.active)).collect::<Vec<_>>(),
        "shown_sheet": ed.active,
        "can_undo": ed.can_undo(),
        "can_redo": ed.can_redo(),
        "available": {
            "layouts": names(&LAYOUTS),
            "themes": theme_names(),
            "shapes": names(&SHAPES),
            "line_styles": names(&EDGES),
        }
    })))
}

fn get_map(ed: &Editor, a: &Args) -> R {
    let si = sheet_index(a, &ed.doc, ed.active)?;
    let sheet = &ed.doc.sheets[si];
    let depth = opt_uint(a, "depth")?;
    let start = match opt_str(a, "topic_id")? {
        Some(id) => sheet.root.find(id).ok_or_else(|| no_topic(id))?,
        None => &sheet.root,
    };
    Ok(Output::Json(json!({
        "sheet": si,
        "sheet_title": sheet.title,
        "layout": name_of(&LAYOUTS, sheet.layout),
        "theme": sheet.theme,
        "topic": topic_json(start, depth),
    })))
}

fn find_topics(ed: &Editor, a: &Args) -> R {
    let q = req_str(a, "query")?.to_lowercase();
    let sheets: Vec<usize> = if opt_bool(a, "all_sheets")?.unwrap_or(false) {
        (0..ed.doc.sheets.len()).collect()
    } else {
        vec![sheet_index(a, &ed.doc, ed.active)?]
    };
    let mut hits = Vec::new();
    for si in sheets {
        let root = &ed.doc.sheets[si].root;
        let mut path: Vec<&str> = Vec::new();
        fn go<'a>(t: &'a Topic, q: &str, si: usize, path: &mut Vec<&'a str>, hits: &mut Vec<Value>) {
            let found = t.title.to_lowercase().contains(q)
                || t.notes.as_deref().is_some_and(|n| n.to_lowercase().contains(q))
                || t.link.as_deref().is_some_and(|l| l.to_lowercase().contains(q))
                || t.labels.iter().any(|l| l.to_lowercase().contains(q));
            if found {
                hits.push(json!({"sheet": si, "id": t.id, "title": t.title, "path": path.clone()}));
            }
            path.push(&t.title);
            for c in &t.children {
                go(c, q, si, path, hits);
            }
            path.pop();
        }
        go(root, &q, si, &mut path, &mut hits);
    }
    Ok(Output::Json(json!({"count": hits.len(), "topics": hits})))
}

fn render_preview(ed: &Editor, a: &Args) -> R {
    let si = sheet_index(a, &ed.doc, ed.active)?;
    let sheet = &ed.doc.sheets[si];
    let max = opt_uint(a, "max_size")?.unwrap_or(1600).clamp(200, 4000) as f32;
    let b = crate::export::scene_for(sheet).bounds;
    // The SVG adds a margin around the map; allow for it.
    let longest = b.w.max(b.h) + 80.0;
    let scale = (max / longest).min(2.0);
    let data = crate::export::png::export_png(sheet, scale)?;
    Ok(Output::Png { data, note: format!("Sheet {si} \"{}\" ({} topics)", sheet.title, sheet.root.count()) })
}

// ---- edit tools -------------------------------------------------------------------

fn add_topics(ed: &mut Editor, a: &Args) -> R {
    let specs = match a.get("topics") {
        Some(Value::Array(v)) if !v.is_empty() => v,
        _ => return Err("topics must be a non-empty list".into()),
    };
    let new: Vec<Topic> = specs.iter().map(build_topic).collect::<Result<_, _>>()?;
    let summary: Vec<Value> = new.iter().map(created_json).collect();
    let index = opt_uint(a, "index")?;
    let parent = opt_str(a, "parent_id")?;
    ed.transaction(|doc, active| {
        let si = sheet_index(a, doc, *active)?;
        let root = &mut doc.sheets[si].root;
        let pid = parent.unwrap_or(&root.id).to_string();
        let p = root.find_mut(&pid).ok_or_else(|| no_topic(&pid))?;
        let at = index.unwrap_or(p.children.len()).min(p.children.len());
        p.collapsed = false;
        p.children.splice(at..at, new);
        Ok(())
    })?;
    Ok(Output::Json(json!({"added": summary})))
}

fn update_topics(ed: &mut Editor, a: &Args) -> R {
    let updates = match a.get("updates") {
        Some(Value::Array(v)) if !v.is_empty() => v,
        _ => return Err("updates must be a non-empty list".into()),
    };
    let changed = ed.transaction(|doc, active| {
        let si = sheet_index(a, doc, *active)?;
        let root = &mut doc.sheets[si].root;
        let mut changed = 0;
        for u in updates {
            let u = u.as_object().ok_or("each update must be an object with an id")?;
            let id = req_str(u, "id")?;
            let t = root.find_mut(id).ok_or_else(|| no_topic(id))?;
            let before = t.clone();
            for k in u.keys() {
                if !["id", "title", "notes", "link", "labels", "collapsed", "style", "clear_style"].contains(&k.as_str()) {
                    return Err(format!("unknown update field {k:?}"));
                }
            }
            if let Some(s) = opt_str(u, "title")? {
                t.title = s.to_string();
            }
            if u.contains_key("notes") {
                t.notes = opt_str(u, "notes")?.filter(|n| !n.trim().is_empty()).map(str::to_string);
            }
            if u.contains_key("link") {
                t.link = opt_str(u, "link")?.map(str::trim).filter(|l| !l.is_empty()).map(str::to_string);
            }
            if let Some(l) = str_list(u, "labels")? {
                t.labels = clean_labels(l);
            }
            if let Some(c) = opt_bool(u, "collapsed")? {
                t.collapsed = c;
            }
            if opt_bool(u, "clear_style")?.unwrap_or(false) {
                t.style = TopicStyle::default();
            }
            if let Some(s) = u.get("style").filter(|v| !v.is_null()) {
                apply_style(&mut t.style, s)?;
            }
            if *t != before {
                changed += 1;
            }
        }
        Ok(changed)
    })?;
    Ok(Output::Json(json!({"changed": changed})))
}

fn move_topics(ed: &mut Editor, a: &Args) -> R {
    let ids = ids_arg(a)?;
    let parent = req_str(a, "parent_id")?;
    let index = opt_uint(a, "index")?;
    let moved = ed.transaction(|doc, active| {
        let si = sheet_index(a, doc, *active)?;
        let root = &mut doc.sheets[si].root;
        root.find(parent).ok_or_else(|| no_topic(parent))?;
        for id in &ids {
            if root.find(id).is_some_and(|t| t.contains(parent)) {
                return Err(format!("cannot move topic {id:?} into itself or one of its own subtopics"));
            }
        }
        let nodes = take_topics(root, &ids)?;
        let n = nodes.len();
        let p = root.find_mut(parent).unwrap();
        let at = index.unwrap_or(p.children.len()).min(p.children.len());
        p.collapsed = false;
        p.children.splice(at..at, nodes);
        Ok(n)
    })?;
    Ok(Output::Json(json!({"moved": moved})))
}

fn delete_topics(ed: &mut Editor, a: &Args) -> R {
    let ids = ids_arg(a)?;
    let (deleted, topics) = ed.transaction(|doc, active| {
        let si = sheet_index(a, doc, *active)?;
        let gone = take_topics(&mut doc.sheets[si].root, &ids)?;
        Ok((gone.len(), gone.iter().map(Topic::count).sum::<usize>()))
    })?;
    Ok(Output::Json(json!({"deleted": deleted, "topics_removed_including_subtopics": topics})))
}

fn import_outline(ed: &mut Editor, a: &Args) -> R {
    let text = req_str(a, "text")?;
    // A title no outline can produce marks "several top-level items, wrapped".
    const WRAP: &str = "\u{0}bw-wrap";
    let tree = match opt_str(a, "format")?.unwrap_or("markdown") {
        "markdown" | "md" => crate::io::markdown::import(text, WRAP),
        "text" | "txt" => crate::io::text::import(text, WRAP),
        f => return Err(format!("unknown format {f:?}; use markdown or text")),
    };
    let replace = opt_bool(a, "replace")?.unwrap_or(false);
    let parent = opt_str(a, "parent_id")?;
    if replace && parent.is_some() {
        return Err("give either parent_id or replace, not both".into());
    }
    let added = ed.transaction(|doc, active| {
        let si = sheet_index(a, doc, *active)?;
        let root = &mut doc.sheets[si].root;
        if replace {
            // Several top-level items: they go under the existing central topic.
            if tree.title != WRAP {
                root.title = tree.title.clone();
                root.notes = tree.notes.clone();
            }
            root.children = tree.children.clone();
            root.collapsed = false;
            return Ok(vec![created_json(root)]);
        }
        let pid = parent.unwrap_or(&root.id).to_string();
        let p = root.find_mut(&pid).ok_or_else(|| no_topic(&pid))?;
        let new = if tree.title == WRAP { tree.children.clone() } else { vec![tree.clone()] };
        if new.is_empty() {
            return Err("the text has no outline items".into());
        }
        let summary = new.iter().map(created_json).collect();
        p.collapsed = false;
        p.children.extend(new);
        Ok(summary)
    })?;
    Ok(Output::Json(json!({"added": added})))
}

fn update_sheet(ed: &mut Editor, a: &Args) -> R {
    let layout = opt_str(a, "layout")?.map(|s| parse_name(&LAYOUTS, "layout", s)).transpose()?;
    let theme = opt_str(a, "theme")?.map(parse_theme).transpose()?;
    let edge = opt_str(a, "line_style")?.map(|s| parse_name(&EDGES, "line_style", s)).transpose()?;
    let title = opt_str(a, "title")?;
    let out = ed.transaction(|doc, active| {
        let si = sheet_index(a, doc, *active)?;
        let s = &mut doc.sheets[si];
        if let Some(t) = title {
            s.title = t.to_string();
        }
        if let Some(l) = layout {
            s.layout = l;
        }
        if let Some(t) = theme {
            s.theme = t.to_string();
        }
        if let Some(e) = edge {
            s.edge_style = e;
        }
        Ok(sheet_json(si, s, *active))
    })?;
    Ok(Output::Json(out))
}

fn add_sheet(ed: &mut Editor, a: &Args) -> R {
    let layout = opt_str(a, "layout")?.map(|s| parse_name(&LAYOUTS, "layout", s)).transpose()?;
    let theme = opt_str(a, "theme")?.map(parse_theme).transpose()?;
    let out = ed.transaction(|doc, active| {
        let n = doc.sheets.len() + 1;
        let title = opt_str(a, "title")?.map(str::to_string).unwrap_or_else(|| format!("Sheet {n}"));
        let root = Topic::new(opt_str(a, "central_topic")?.unwrap_or("Central Topic"));
        let mut s = Sheet::new(title, root);
        if let Some(l) = layout {
            s.layout = l;
        }
        if let Some(t) = theme {
            s.theme = t.to_string();
        }
        doc.sheets.push(s);
        *active = doc.sheets.len() - 1;
        Ok(sheet_json(*active, &doc.sheets[*active], *active))
    })?;
    Ok(Output::Json(out))
}

fn delete_sheet(ed: &mut Editor, a: &Args) -> R {
    if !a.contains_key("sheet") {
        return Err("sheet is required".into());
    }
    let title = ed.transaction(|doc, active| {
        let si = sheet_index(a, doc, *active)?;
        if doc.sheets.len() <= 1 {
            return Err("the last sheet cannot be deleted".into());
        }
        let s = doc.sheets.remove(si);
        if *active > si || *active >= doc.sheets.len() {
            *active = active.saturating_sub(1);
        }
        Ok(s.title)
    })?;
    Ok(Output::Json(json!({"deleted": title, "shown_sheet": ed.active})))
}

fn show_sheet(ed: &mut Editor, a: &Args) -> R {
    if !a.contains_key("sheet") {
        return Err("sheet is required".into());
    }
    let si = sheet_index(a, &ed.doc, ed.active)?;
    ed.select_sheet(si);
    Ok(Output::Json(sheet_json(si, ed.sheet(), ed.active)))
}

fn history(ed: &mut Editor, a: &Args, undo: bool) -> R {
    let steps = opt_uint(a, "steps")?.unwrap_or(1).clamp(1, 50);
    let mut done = 0;
    for _ in 0..steps {
        if !(if undo { ed.undo() } else { ed.redo() }) {
            break;
        }
        done += 1;
    }
    Ok(Output::Json(json!({
        if undo { "undone" } else { "redone" }: done,
        "can_undo": ed.can_undo(),
        "can_redo": ed.can_redo(),
    })))
}

// ---- base64 (for images over JSON) ------------------------------------------------

pub fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = (b[0] as u32) << 16 | (b[1] as u32) << 8 | b[2] as u32;
        for i in 0..4 {
            if i <= chunk.len() {
                s.push(T[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                s.push('=');
            }
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn json_of(r: Option<R>) -> Value {
        match r.expect("known tool") {
            Ok(Output::Json(v)) => v,
            Ok(Output::Png { .. }) => panic!("expected JSON"),
            Err(e) => panic!("tool failed: {e}"),
        }
    }

    fn err_of(r: Option<R>) -> String {
        match r.expect("known tool") {
            Err(e) => e,
            Ok(_) => panic!("expected an error"),
        }
    }

    #[test]
    fn every_listed_tool_dispatches() {
        let mut ed = Editor::default();
        for t in tools() {
            let name = t["name"].as_str().unwrap();
            assert!(call(&mut ed, name, &json!({})).is_some(), "{name} is listed but not handled");
        }
        assert!(call(&mut ed, "nope", &json!({})).is_none());
    }

    #[test]
    fn add_nested_topics_is_one_undo_step() {
        let mut ed = Editor::default();
        let before = ed.root().count();
        let v = json_of(call(
            &mut ed,
            "add_topics",
            &json!({"topics": [
                {"title": "Goals", "notes": "why", "labels": ["q1"], "style": {"fill": "#ff0000", "shape": "capsule"},
                 "children": [{"title": "Grow"}, {"title": "Ship"}]},
                {"title": "Risks"}
            ], "index": 0}),
        ));
        assert_eq!(ed.root().count(), before + 4);
        let goals = &ed.root().children[0];
        assert_eq!(goals.title, "Goals");
        assert_eq!(goals.style.shape, Some(BubbleShape::Capsule));
        assert_eq!(v["added"][0]["id"], json!(goals.id));
        assert_eq!(v["added"][0]["children"][1]["title"], json!("Ship"));
        assert!(ed.undo());
        assert_eq!(ed.root().count(), before);
        assert!(!ed.can_undo());
    }

    #[test]
    fn failed_batch_changes_nothing() {
        let mut ed = Editor::default();
        let first = ed.root().children[0].id.clone();
        let snapshot = ed.doc.clone();
        let e = err_of(call(
            &mut ed,
            "update_topics",
            &json!({"updates": [{"id": first, "title": "Changed"}, {"id": "missing", "title": "x"}]}),
        ));
        assert!(e.contains("missing"));
        assert_eq!(ed.doc, snapshot);
        assert!(!ed.can_undo());
    }

    #[test]
    fn update_style_and_clear() {
        let mut ed = Editor::default();
        let id = ed.root().children[1].id.clone();
        json_of(call(
            &mut ed,
            "update_topics",
            &json!({"updates": [{"id": id, "title": "B", "style": {"bold": true, "line_color": "#00ff00"}}]}),
        ));
        let t = ed.topic(&id).unwrap();
        assert_eq!((t.title.as_str(), t.style.bold), ("B", Some(true)));
        json_of(call(&mut ed, "update_topics", &json!({"updates": [{"id": id, "style": {"bold": null}}]})));
        assert_eq!(ed.topic(&id).unwrap().style.bold, None);
        assert_eq!(ed.topic(&id).unwrap().style.line_color, Some(Color::rgb(0, 255, 0)));
        let e = err_of(call(&mut ed, "update_topics", &json!({"updates": [{"id": id, "style": {"colour": "#fff"}}]})));
        assert!(e.contains("unknown style field"));
    }

    #[test]
    fn move_and_delete() {
        let mut ed = Editor::default();
        let kids: Vec<TopicId> = ed.root().children.iter().map(|c| c.id.clone()).collect();
        json_of(call(&mut ed, "move_topics", &json!({"ids": [kids[0], kids[2]], "parent_id": kids[1]})));
        assert_eq!(ed.root().children.len(), 1);
        assert_eq!(ed.root().children[0].children.len(), 2);
        let e = err_of(call(&mut ed, "move_topics", &json!({"ids": [kids[1]], "parent_id": kids[0]})));
        assert!(e.contains("into itself"));
        let root = ed.root().id.clone();
        assert!(err_of(call(&mut ed, "delete_topics", &json!({"ids": [root]}))).contains("central topic"));
        let v = json_of(call(&mut ed, "delete_topics", &json!({"ids": [kids[1], kids[0]]})));
        assert_eq!(v["deleted"], json!(1));
        assert_eq!(v["topics_removed_including_subtopics"], json!(3));
        assert_eq!(ed.root().children.len(), 0);
    }

    #[test]
    fn reorder_within_parent() {
        let mut ed = Editor::default();
        let root = ed.root().id.clone();
        let last = ed.root().children[2].id.clone();
        json_of(call(&mut ed, "move_topics", &json!({"ids": [last], "parent_id": root, "index": 0})));
        assert_eq!(ed.root().children[0].id, last);
    }

    #[test]
    fn import_markdown_outline() {
        let mut ed = Editor::default();
        let md = "- Alpha\n  - A1\n- Beta\n";
        let v = json_of(call(&mut ed, "import_outline", &json!({"text": md})));
        assert_eq!(v["added"].as_array().unwrap().len(), 2);
        assert_eq!(ed.root().children.len(), 5);
        json_of(call(&mut ed, "import_outline", &json!({"text": "# Plan\n## One\n## Two\n", "replace": true})));
        assert_eq!(ed.root().shape(), "Plan\n  One\n  Two\n");
    }

    #[test]
    fn sheets_and_history() {
        let mut ed = Editor::default();
        let v = json_of(call(&mut ed, "add_sheet", &json!({"title": "Two", "layout": "tree", "theme": "midnight"})));
        assert_eq!(v["index"], json!(1));
        assert_eq!(ed.active, 1);
        assert_eq!(ed.sheet().theme, "Midnight");
        json_of(call(&mut ed, "update_sheet", &json!({"sheet": 0, "layout": "timeline_down"})));
        assert_eq!(ed.doc.sheets[0].layout, LayoutKind::TimelineDown);
        assert!(err_of(call(&mut ed, "update_sheet", &json!({"layout": "spiral"}))).contains("mind_map"));
        json_of(call(&mut ed, "show_sheet", &json!({"sheet": 0})));
        assert_eq!(ed.active, 0);
        json_of(call(&mut ed, "delete_sheet", &json!({"sheet": 1})));
        assert_eq!(ed.doc.sheets.len(), 1);
        assert!(err_of(call(&mut ed, "delete_sheet", &json!({"sheet": 0}))).contains("last sheet"));
        let v = json_of(call(&mut ed, "undo", &json!({"steps": 10})));
        assert_eq!(v["undone"], json!(3));
        assert_eq!(ed.doc.sheets[0].layout, LayoutKind::MindMap);
    }

    #[test]
    fn read_tools() {
        let mut ed = Editor::default();
        let v = json_of(call(&mut ed, "get_map", &json!({"depth": 0})));
        assert_eq!(v["topic"]["children_count"], json!(3));
        let v = json_of(call(&mut ed, "find_topics", &json!({"query": "idea 2"})));
        assert_eq!(v["count"], json!(1));
        assert_eq!(v["topics"][0]["path"], json!(["Central Topic"]));
        let v = json_of(call(&mut ed, "get_document", &json!({})));
        assert_eq!(v["sheets"][0]["topic_count"], json!(4));
        match call(&mut ed, "render_preview", &json!({"max_size": 300})).unwrap() {
            Ok(Output::Png { data, .. }) => assert!(data.starts_with(b"\x89PNG")),
            _ => panic!("expected a PNG"),
        }
    }

    #[test]
    fn base64_matches_reference() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn links_and_omarchy_theme_through_automation() {
        let mut ed = Editor::default();
        assert_eq!(ed.sheet().theme, "Omarchy");
        let v = json_of(call(
            &mut ed,
            "add_topics",
            &json!({"topics": [{"title": "Architecture", "link": "[[Architecture]]"}]}),
        ));
        let id = v["added"][0]["id"].as_str().unwrap().to_string();
        assert_eq!(ed.topic(&id).unwrap().link.as_deref(), Some("[[Architecture]]"));
        let map = json_of(call(&mut ed, "get_map", &json!({})));
        assert!(map["topic"]["children"].as_array().unwrap().iter().any(|c| c["link"] == json!("[[Architecture]]")));
        json_of(call(&mut ed, "update_topics", &json!({"updates": [{"id": id, "link": "https://example.com"}]})));
        assert_eq!(ed.topic(&id).unwrap().link.as_deref(), Some("https://example.com"));
        json_of(call(&mut ed, "update_topics", &json!({"updates": [{"id": id, "link": null}]})));
        assert_eq!(ed.topic(&id).unwrap().link, None);
        json_of(call(&mut ed, "update_sheet", &json!({"theme": "omarchy"})));
        assert_eq!(ed.sheet().theme, "Omarchy");
    }

    #[test]
    fn extended_style_fields_through_automation() {
        let mut ed = Editor::default();
        let id = ed.root().children[0].id.clone();
        json_of(call(
            &mut ed,
            "update_topics",
            &json!({"updates": [{"id": id, "style": {
                "underline": true,
                "strikethrough": true,
                "text_align": "left",
                "max_width": 200.0
            }}]}),
        ));
        let t = ed.topic(&id).unwrap();
        assert_eq!(t.style.underline, Some(true));
        assert_eq!(t.style.strikethrough, Some(true));
        assert_eq!(t.style.text_align, Some(TextAlign::Left));
        assert_eq!(t.style.max_width, Some(200.0));

        let map = json_of(call(&mut ed, "get_map", &json!({})));
        let s = &map["topic"]["children"][0]["style"];
        assert_eq!(s["underline"], json!(true));
        assert_eq!(s["strikethrough"], json!(true));
        assert_eq!(s["text_align"], json!("left"));
        assert_eq!(s["max_width"], json!(200.0));

        json_of(call(
            &mut ed,
            "update_topics",
            &json!({"updates": [{"id": id, "style": {
                "underline": null,
                "strikethrough": null,
                "text_align": null,
                "max_width": null
            }}]}),
        ));
        assert!(ed.topic(&id).unwrap().style.is_empty());
    }
}
