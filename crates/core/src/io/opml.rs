//! OPML outlines (used by many outliners and note apps).

use super::{parse_xml, wrap_roots, xml_escape, Element};
use crate::model::Topic;

fn outline(e: &Element) -> Topic {
    let title = e.attr("text").or_else(|| e.attr("title")).unwrap_or("");
    let mut t = Topic::new(title);
    t.notes = e.attr("_note").map(str::to_string).filter(|n| !n.trim().is_empty());
    t.children = e.children_named("outline").map(outline).collect();
    t
}

pub fn import(src: &str, fallback_title: &str) -> Result<Topic, String> {
    let root = parse_xml(src)?;
    if root.name != "opml" {
        return Err("Not an OPML file".into());
    }
    let body = root.child("body").ok_or("OPML file has no body")?;
    let title = root
        .child("head")
        .and_then(|h| h.child("title"))
        .map(|t| t.all_text())
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| fallback_title.to_string());
    let tops: Vec<Topic> = body.children_named("outline").map(outline).collect();
    if tops.is_empty() {
        return Ok(Topic::new(title));
    }
    Ok(wrap_roots(tops, &title))
}

pub fn export(root: &Topic, title: &str) -> String {
    fn go(t: &Topic, depth: usize, out: &mut String) {
        let pad = "  ".repeat(depth + 2);
        out.push_str(&format!("{pad}<outline text=\"{}\"", xml_escape(&t.title)));
        if let Some(n) = &t.notes {
            out.push_str(&format!(" _note=\"{}\"", xml_escape(n)));
        }
        if t.children.is_empty() {
            out.push_str("/>\n");
        } else {
            out.push_str(">\n");
            for c in &t.children {
                go(c, depth + 1, out);
            }
            out.push_str(&format!("{pad}</outline>\n"));
        }
    }
    let mut out = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<opml version=\"2.0\">\n  <head>\n    <title>{}</title>\n  </head>\n  <body>\n",
        xml_escape(title)
    );
    go(root, 0, &mut out);
    out.push_str("  </body>\n</opml>\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::io::test_util::sample;

    #[test]
    fn roundtrip() {
        let t = sample();
        let back = import(&export(&t, "Doc"), "x").unwrap();
        assert_eq!(back.shape(), t.shape());
        assert_eq!(back.children[0].notes, t.children[0].notes);
    }

    #[test]
    fn many_top_level_outlines() {
        let src = r#"<opml version="2.0"><head><title>T</title></head><body>
            <outline text="a"/><outline text="b"><outline text="c"/></outline></body></opml>"#;
        assert_eq!(import(src, "x").unwrap().shape(), "T\n  a\n  b\n    c\n");
    }
}
