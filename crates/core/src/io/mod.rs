//! File formats. [`open_path`] and [`save_path`] pick the format from the
//! file extension.

pub mod freemind;
pub mod markdown;
pub mod native;
pub mod opml;
pub mod text;
pub mod xmind;

use std::path::Path;

use crate::model::{Document, Sheet, Topic};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Native,
    XMind,
    Markdown,
    Opml,
    FreeMind,
    Text,
    Svg,
    Png,
    Pdf,
}

impl Format {
    pub fn from_path(path: &Path) -> Option<Format> {
        let ext = path.extension()?.to_str()?.to_ascii_lowercase();
        Some(match ext.as_str() {
            "bwmap" | "json" => Format::Native,
            "xmind" => Format::XMind,
            "md" | "markdown" => Format::Markdown,
            "opml" => Format::Opml,
            "mm" => Format::FreeMind,
            "txt" | "text" => Format::Text,
            "svg" => Format::Svg,
            "png" => Format::Png,
            "pdf" => Format::Pdf,
            _ => return None,
        })
    }

    /// Formats that keep everything (all sheets, styles, notes, labels).
    pub fn is_full_fidelity(self) -> bool {
        matches!(self, Format::Markdown | Format::Native)
    }
}

/// Extensions for the open dialog.
pub const OPEN_EXTENSIONS: &[&str] = &["md", "markdown", "xmind", "opml", "mm", "txt", "bwmap"];

/// Opens a map file with all branches expanded (the default).
pub fn open_path(path: &Path) -> Result<Document, String> {
    open_path_with_options(path, false)
}

/// Opens a map file. When `preserve_fold_state` is `false`, all branches are
/// expanded on load; when `true`, saved collapsed states are kept.
pub fn open_path_with_options(path: &Path, preserve_fold_state: bool) -> Result<Document, String> {
    let fmt = Format::from_path(path).ok_or("Unknown file type")?;
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let text = || String::from_utf8_lossy(&bytes).trim_start_matches('\u{feff}').to_string();
    let title = path.file_stem().and_then(|s| s.to_str()).unwrap_or("Imported");
    let single = |root: Topic| Document { sheets: vec![Sheet::new(title, root)] };
    let mut doc = match fmt {
        Format::Native => native::from_json(&text()),
        Format::XMind => xmind::read(&bytes),
        Format::Markdown => Ok(markdown::read_document(&text(), title)),
        Format::Opml => opml::import(&text(), title).map(single),
        Format::FreeMind => freemind::import(&text()).map(single),
        Format::Text => Ok(single(text::import(&text(), title))),
        Format::Svg | Format::Png | Format::Pdf => Err("This is an export-only format".into()),
    }?;
    if !preserve_fold_state {
        doc.expand_all();
    }
    Ok(doc)
}

/// Writes the active sheet (or whole document for multi-sheet formats) without
/// persisting collapsed branch state in document formats (the default).
pub fn save_path(path: &Path, doc: &Document, active: usize) -> Result<(), String> {
    save_path_with_options(path, doc, active, false)
}

/// Writes the active sheet (or whole document for multi-sheet formats).
/// When `save_fold_state` is `false`, document formats are written with all
/// branches expanded; visual exports (`.svg`, `.png`, `.pdf`) still render the
/// current view.
pub fn save_path_with_options(
    path: &Path,
    doc: &Document,
    active: usize,
    save_fold_state: bool,
) -> Result<(), String> {
    let fmt = Format::from_path(path).ok_or("Unknown file type")?;
    let expanded;
    let doc = if !save_fold_state
        && !matches!(fmt, Format::Svg | Format::Png | Format::Pdf)
        && doc.any_collapsed()
    {
        expanded = doc.expanded_clone();
        &expanded
    } else {
        doc
    };
    let sheet = &doc.sheets[active];
    let bytes: Vec<u8> = match fmt {
        Format::Native => native::to_json(doc).into_bytes(),
        Format::XMind => xmind::write(doc)?,
        Format::Markdown => markdown::write_document(doc).into_bytes(),
        Format::Opml => opml::export(&sheet.root, &sheet.title).into_bytes(),
        Format::FreeMind => freemind::export(&sheet.root).into_bytes(),
        Format::Text => text::export(&sheet.root).into_bytes(),
        Format::Svg => crate::export::svg::export_svg(sheet).into_bytes(),
        Format::Png => crate::export::png::export_png(sheet, 2.0)?,
        Format::Pdf => crate::export::pdf::export_pdf(sheet),
    };
    // Write to a temporary file first so a failed save never truncates the original.
    let tmp = path.with_extension("bw-tmp");
    std::fs::write(&tmp, bytes).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        e.to_string()
    })
}

pub fn xml_escape(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            '\'' => o.push_str("&apos;"),
            '\n' => o.push_str("&#10;"),
            '\r' => {}
            c => o.push(c),
        }
    }
    o
}

/// Escape for element text (newlines kept as-is).
pub fn xml_text(s: &str) -> String {
    xml_escape(s).replace("&#10;", "\n")
}

// ---- a tiny XML tree, enough for OPML, FreeMind and legacy XMind --------

#[derive(Debug, Default, Clone)]
pub struct Element {
    /// Local name, namespace prefix removed.
    pub name: String,
    pub attrs: Vec<(String, String)>,
    pub children: Vec<Element>,
    pub text: String,
}

impl Element {
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }
    pub fn child(&self, name: &str) -> Option<&Element> {
        self.children.iter().find(|c| c.name == name)
    }
    pub fn children_named<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Element> + 'a {
        self.children.iter().filter(move |c| c.name == name)
    }
    /// All text inside, depth first.
    pub fn all_text(&self) -> String {
        let mut s = self.text.clone();
        for c in &self.children {
            let t = c.all_text();
            if !t.is_empty() {
                if !s.is_empty() && matches!(c.name.as_str(), "p" | "div" | "br" | "li") {
                    s.push('\n');
                }
                s.push_str(&t);
            }
        }
        s
    }
}

fn local(name: &[u8]) -> String {
    let s = String::from_utf8_lossy(name);
    s.rsplit(':').next().unwrap_or(&s).to_string()
}

pub fn parse_xml(src: &str) -> Result<Element, String> {
    use quick_xml::events::{BytesStart, Event};
    use quick_xml::Reader;

    fn start(e: &BytesStart) -> Result<Element, String> {
        let mut el = Element { name: local(e.name().as_ref()), ..Default::default() };
        for a in e.attributes().with_checks(false) {
            let a = a.map_err(|e| e.to_string())?;
            let v = a.unescape_value().map(|v| v.to_string()).unwrap_or_default();
            el.attrs.push((local(a.key.as_ref()), v));
        }
        Ok(el)
    }

    let mut reader = Reader::from_str(src);
    reader.config_mut().trim_text(true);
    let mut stack: Vec<Element> = vec![Element { name: "#document".into(), ..Default::default() }];
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => stack.push(start(&e)?),
            Ok(Event::Empty(e)) => {
                let el = start(&e)?;
                stack.last_mut().unwrap().children.push(el);
            }
            Ok(Event::End(_)) => {
                if stack.len() > 1 {
                    let el = stack.pop().unwrap();
                    stack.last_mut().unwrap().children.push(el);
                }
            }
            Ok(Event::Text(t)) => {
                let s = t.unescape().map(|s| s.to_string()).unwrap_or_default();
                stack.last_mut().unwrap().text.push_str(&s);
            }
            Ok(Event::CData(t)) => {
                stack.last_mut().unwrap().text.push_str(&String::from_utf8_lossy(&t));
            }
            Ok(Event::Eof) => break,
            Ok(_) => {}
            Err(e) => return Err(format!("XML error at {}: {e}", reader.buffer_position())),
        }
    }
    while stack.len() > 1 {
        let el = stack.pop().unwrap();
        stack.last_mut().unwrap().children.push(el);
    }
    stack.pop().unwrap().children.into_iter().next().ok_or_else(|| "Empty XML document".into())
}

/// Root topic for formats that may have several top-level items.
pub(crate) fn wrap_roots(mut roots: Vec<Topic>, title: &str) -> Topic {
    if roots.len() == 1 {
        roots.pop().unwrap()
    } else {
        Topic::new(title).with_children(roots)
    }
}

#[cfg(test)]
pub(crate) mod test_util {
    use crate::model::Topic;

    pub fn sample() -> Topic {
        let mut a = Topic::new("Plan & \"goals\"");
        a.notes = Some("Line one\nLine two".into());
        a.labels = vec!["urgent".into(), "q3".into()];
        let mut b = Topic::new("Café <beta>");
        b.collapsed = true;
        b.children = vec![Topic::new("Deep one"), Topic::new("Deep two")];
        a.children = vec![b, Topic::new("Leaf")];
        Topic::new("Central").with_children(vec![a, Topic::new("Second branch"), Topic::new("Third")])
    }
}
