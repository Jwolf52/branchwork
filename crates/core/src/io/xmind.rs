//! `.xmind` files, for interoperability.
//!
//! A `.xmind` file is a zip archive. Newer files hold `content.json` (a list
//! of sheets, each with a `rootTopic` whose children sit under
//! `children.attached`). Older files hold `content.xml` with the same tree
//! as XML. We read both and write both, so old and new readers can open the
//! files we save. Only the tree, titles, notes, labels, folding, layout and
//! basic text/fill styles are mapped.

use std::io::{Cursor, Read, Write};

use serde_json::{json, Map, Value};

use super::{parse_xml, xml_escape, xml_text, Element};
use crate::model::{Color, Document, LayoutKind, Sheet, Topic, TopicStyle};

const STRUCT_MAP: &str = "org.xmind.ui.map.unbalanced";
const STRUCT_LOGIC: &str = "org.xmind.ui.logic.right";
const STRUCT_TREE: &str = "org.xmind.ui.org-chart.down";

const STRUCT_TIMELINE_DOWN: &str = "org.xmind.ui.timeline.vertical";
const STRUCT_TIMELINE_ACROSS: &str = "org.xmind.ui.timeline.horizontal";

fn structure_to_layout(s: &str) -> LayoutKind {
    if s.contains("timeline.vertical") {
        LayoutKind::TimelineDown
    } else if s.contains("timeline") {
        LayoutKind::TimelineAcross
    } else if s.contains("logic") || s.contains("fishbone") {
        LayoutKind::Logic
    } else if s.contains("org-chart") || s.contains("tree") {
        LayoutKind::Tree
    } else {
        LayoutKind::MindMap
    }
}

fn layout_to_structure(l: LayoutKind) -> &'static str {
    match l {
        LayoutKind::MindMap => STRUCT_MAP,
        LayoutKind::Logic => STRUCT_LOGIC,
        LayoutKind::Tree => STRUCT_TREE,
        LayoutKind::TimelineDown => STRUCT_TIMELINE_DOWN,
        LayoutKind::TimelineAcross => STRUCT_TIMELINE_ACROSS,
    }
}

// ---- reading -------------------------------------------------------------

/// True if the file was saved by Branchwork (so saving over it loses nothing
/// Branchwork didn't write in the first place).
pub fn created_by_branchwork(bytes: &[u8]) -> bool {
    let Ok(mut zip) = zip::ZipArchive::new(Cursor::new(bytes)) else { return false };
    let Ok(mut f) = zip.by_name("metadata.json") else { return false };
    let mut s = String::new();
    if f.read_to_string(&mut s).is_err() {
        return false;
    }
    serde_json::from_str::<Value>(&s)
        .ok()
        .and_then(|v| v.pointer("/creator/name").and_then(Value::as_str).map(|n| n == "Branchwork"))
        .unwrap_or(false)
}

pub fn read(bytes: &[u8]) -> Result<Document, String> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|_| "Not a valid .xmind file (not a zip archive)")?;
    let mut entry = |name: &str| -> Option<String> {
        let mut f = zip.by_name(name).ok()?;
        let mut s = String::new();
        f.read_to_string(&mut s).ok()?;
        Some(s)
    };
    if let Some(json) = entry("content.json") {
        return read_json(&json);
    }
    if let Some(xml) = entry("content.xml") {
        return read_xml(&xml);
    }
    Err("The .xmind file has no content (it may be password protected)".into())
}

fn read_json(src: &str) -> Result<Document, String> {
    let v: Value = serde_json::from_str(src).map_err(|e| format!("content.json: {e}"))?;
    let sheets = v.as_array().ok_or("content.json is not a list of sheets")?;
    let mut out = Vec::new();
    for (i, s) in sheets.iter().enumerate() {
        let Some(rt) = s.get("rootTopic") else { continue };
        let mut sheet = Sheet::new(
            s.get("title").and_then(Value::as_str).unwrap_or(&format!("Sheet {}", i + 1)),
            json_topic(rt),
        );
        if let Some(sc) = rt.get("structureClass").and_then(Value::as_str) {
            sheet.layout = structure_to_layout(sc);
        }
        out.push(sheet);
    }
    if out.is_empty() {
        return Err("No sheets found".into());
    }
    Ok(Document { sheets: out })
}

fn json_topic(v: &Value) -> Topic {
    let mut t = Topic::new(v.get("title").and_then(Value::as_str).unwrap_or(""));
    if let Some(id) = v.get("id").and_then(Value::as_str) {
        t.id = id.to_string();
    }
    t.notes = v
        .pointer("/notes/plain/content")
        .and_then(Value::as_str)
        .map(str::to_string)
        .filter(|s| !s.trim().is_empty());
    if let Some(labels) = v.get("labels").and_then(Value::as_array) {
        t.labels = labels.iter().filter_map(Value::as_str).map(str::to_string).collect();
    }
    t.collapsed = v.get("branch").and_then(Value::as_str) == Some("folded");
    if let Some(p) = v.pointer("/style/properties").and_then(Value::as_object) {
        t.style = style_from_props(|k| p.get(k).and_then(Value::as_str).map(str::to_string));
    }
    if let Some(ch) = v.get("children") {
        // Attached children first, then floating (detached) topics so nothing is lost.
        for kind in ["attached", "detached"] {
            if let Some(list) = ch.get(kind).and_then(Value::as_array) {
                t.children.extend(list.iter().map(json_topic));
            }
        }
    }
    t
}

fn style_from_props(get: impl Fn(&str) -> Option<String>) -> TopicStyle {
    let col = |k: &str| get(k).and_then(|s| Color::from_hex(&s));
    TopicStyle {
        fill: col("svg:fill"),
        border: col("border-line-color"),
        text_color: col("fo:color"),
        font_size: get("fo:font-size").and_then(|s| s.trim_end_matches("pt").trim_end_matches("px").parse().ok()),
        bold: get("fo:font-weight").map(|w| w == "bold" || w.parse::<u32>().is_ok_and(|n| n >= 600)),
        italic: get("fo:font-style").map(|s| s == "italic"),
        underline: None,
        strikethrough: None,
        text_align: None,
        max_width: None,
        line_color: col("line-color"),
        line_style: None,
        shape: None,
    }
}

fn read_xml(src: &str) -> Result<Document, String> {
    let root = parse_xml(src)?;
    let mut out = Vec::new();
    for (i, s) in root.children_named("sheet").enumerate() {
        let Some(rt) = s.child("topic") else { continue };
        let title = s.child("title").map(|t| t.all_text()).unwrap_or_else(|| format!("Sheet {}", i + 1));
        let mut sheet = Sheet::new(title, xml_topic(rt));
        if let Some(sc) = rt.attr("structure-class") {
            sheet.layout = structure_to_layout(sc);
        }
        out.push(sheet);
    }
    if out.is_empty() {
        return Err("No sheets found".into());
    }
    Ok(Document { sheets: out })
}

fn xml_topic(e: &Element) -> Topic {
    let mut t = Topic::new(e.child("title").map(|t| t.all_text()).unwrap_or_default());
    if let Some(id) = e.attr("id") {
        t.id = id.to_string();
    }
    t.collapsed = e.attr("branch") == Some("folded");
    t.notes = e
        .child("notes")
        .and_then(|n| n.child("plain"))
        .map(|p| p.all_text())
        .filter(|s| !s.trim().is_empty());
    if let Some(l) = e.child("labels") {
        t.labels = l.children_named("label").map(|l| l.all_text()).collect();
    }
    if let Some(ch) = e.child("children") {
        for kind in ["attached", "detached"] {
            for topics in ch.children_named("topics").filter(|t| t.attr("type") == Some(kind)) {
                t.children.extend(topics.children_named("topic").map(xml_topic));
            }
        }
    }
    t
}

// ---- writing -------------------------------------------------------------

fn topic_json(t: &Topic, structure: Option<&str>) -> Value {
    let mut o = Map::new();
    o.insert("id".into(), json!(t.id));
    o.insert("class".into(), json!("topic"));
    o.insert("title".into(), json!(t.title));
    if let Some(s) = structure {
        o.insert("structureClass".into(), json!(s));
    }
    if let Some(n) = &t.notes {
        o.insert("notes".into(), json!({ "plain": { "content": n } }));
    }
    if !t.labels.is_empty() {
        o.insert("labels".into(), json!(t.labels));
    }
    if t.collapsed {
        o.insert("branch".into(), json!("folded"));
    }
    let props = style_props(&t.style);
    if !props.is_empty() {
        let p: Map<String, Value> = props.into_iter().map(|(k, v)| (k.to_string(), json!(v))).collect();
        o.insert("style".into(), json!({ "id": format!("s{}", t.id), "properties": p }));
    }
    if !t.children.is_empty() {
        let kids: Vec<Value> = t.children.iter().map(|c| topic_json(c, None)).collect();
        o.insert("children".into(), json!({ "attached": kids }));
    }
    Value::Object(o)
}

fn style_props(s: &TopicStyle) -> Vec<(&'static str, String)> {
    let mut p = Vec::new();
    if let Some(c) = s.fill {
        p.push(("svg:fill", c.to_hex()));
    }
    if let Some(c) = s.border {
        p.push(("border-line-color", c.to_hex()));
    }
    if let Some(c) = s.text_color {
        p.push(("fo:color", c.to_hex()));
    }
    if let Some(sz) = s.font_size {
        p.push(("fo:font-size", format!("{}pt", sz.round())));
    }
    if let Some(b) = s.bold {
        p.push(("fo:font-weight", if b { "bold" } else { "normal" }.into()));
    }
    if let Some(i) = s.italic {
        p.push(("fo:font-style", if i { "italic" } else { "normal" }.into()));
    }
    if let Some(c) = s.line_color {
        p.push(("line-color", c.to_hex()));
    }
    p
}

fn topic_xml(t: &Topic, structure: Option<&str>, out: &mut String) {
    out.push_str(&format!("<topic id=\"{}\"", xml_escape(&t.id)));
    if t.collapsed {
        out.push_str(" branch=\"folded\"");
    }
    if let Some(s) = structure {
        out.push_str(&format!(" structure-class=\"{s}\""));
    }
    out.push_str(&format!("><title>{}</title>", xml_text(&t.title)));
    if let Some(n) = &t.notes {
        out.push_str(&format!("<notes><plain>{}</plain></notes>", xml_text(n)));
    }
    if !t.labels.is_empty() {
        out.push_str("<labels>");
        for l in &t.labels {
            out.push_str(&format!("<label>{}</label>", xml_text(l)));
        }
        out.push_str("</labels>");
    }
    if !t.children.is_empty() {
        out.push_str("<children><topics type=\"attached\">");
        for c in &t.children {
            topic_xml(c, None, out);
        }
        out.push_str("</topics></children>");
    }
    out.push_str("</topic>");
}

pub fn write(doc: &Document) -> Result<Vec<u8>, String> {
    let sheets: Vec<Value> = doc
        .sheets
        .iter()
        .map(|s| {
            json!({
                "id": s.id,
                "class": "sheet",
                "title": s.title,
                "rootTopic": topic_json(&s.root, Some(layout_to_structure(s.layout))),
            })
        })
        .collect();
    let content_json = serde_json::to_string(&sheets).map_err(|e| e.to_string())?;

    let mut content_xml = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"no\"?>\
         <xmap-content xmlns=\"urn:xmind:xmap:xmlns:content:2.0\" version=\"2.0\">",
    );
    for s in &doc.sheets {
        content_xml.push_str(&format!("<sheet id=\"{}\">", xml_escape(&s.id)));
        topic_xml(&s.root, Some(layout_to_structure(s.layout)), &mut content_xml);
        content_xml.push_str(&format!("<title>{}</title></sheet>", xml_text(&s.title)));
    }
    content_xml.push_str("</xmap-content>");

    let metadata = json!({ "creator": { "name": "Branchwork", "version": env!("CARGO_PKG_VERSION") } }).to_string();
    let manifest_json = json!({ "file-entries": { "content.json": {}, "metadata.json": {} } }).to_string();
    let manifest_xml = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"no\"?>\
        <manifest xmlns=\"urn:xmind:xmap:xmlns:manifest:1.0\">\
        <file-entry full-path=\"content.xml\" media-type=\"text/xml\"/>\
        <file-entry full-path=\"META-INF/\" media-type=\"\"/>\
        <file-entry full-path=\"META-INF/manifest.xml\" media-type=\"text/xml\"/>\
        </manifest>";

    let mut zw = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let opt = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for (name, body) in [
        ("content.json", content_json.as_str()),
        ("metadata.json", metadata.as_str()),
        ("manifest.json", manifest_json.as_str()),
        ("content.xml", content_xml.as_str()),
        ("META-INF/manifest.xml", manifest_xml),
    ] {
        zw.start_file(name, opt).map_err(|e| e.to_string())?;
        zw.write_all(body.as_bytes()).map_err(|e| e.to_string())?;
    }
    Ok(zw.finish().map_err(|e| e.to_string())?.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::io::test_util::sample;

    #[test]
    fn roundtrip_json_and_xml() {
        let mut doc = Document::from_root(sample());
        doc.sheets[0].layout = LayoutKind::Logic;
        doc.sheets[0].root.style.fill = Some(Color::rgb(10, 20, 30));
        doc.sheets[0].root.style.bold = Some(true);
        doc.sheets.push(Sheet::blank(2));
        let bytes = write(&doc).unwrap();

        assert!(created_by_branchwork(&bytes));
        let back = read(&bytes).unwrap();
        assert_eq!(back.sheets.len(), 2);
        let (a, b) = (&doc.sheets[0], &back.sheets[0]);
        assert_eq!(a.root, b.root);
        assert_eq!(b.layout, LayoutKind::Logic);
        assert_eq!(a.title, b.title);

        // The legacy XML copy alone must give the same tree (styles aside).
        let mut zip = zip::ZipArchive::new(Cursor::new(&bytes)).unwrap();
        let mut xml = String::new();
        zip.by_name("content.xml").unwrap().read_to_string(&mut xml).unwrap();
        let legacy = read_xml(&xml).unwrap();
        let mut expected = a.root.clone();
        expected.style = TopicStyle::default();
        assert_eq!(legacy.sheets[0].root, expected);
        assert_eq!(legacy.sheets[0].layout, LayoutKind::Logic);
    }

    #[test]
    fn reads_detached_topics() {
        let src = r#"[{"id":"s","class":"sheet","title":"S","rootTopic":{"id":"r","title":"R",
            "children":{"attached":[{"id":"a","title":"A"}],"detached":[{"id":"f","title":"Float"}]}}}]"#;
        let d = read_json(src).unwrap();
        assert_eq!(d.sheets[0].root.shape(), "R\n  A\n  Float\n");
    }

    #[test]
    fn rejects_non_zip() {
        assert!(read(b"hello").is_err());
    }
}
