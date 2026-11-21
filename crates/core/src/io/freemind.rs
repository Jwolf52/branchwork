//! FreeMind / Freeplane `.mm` files.

use super::{parse_xml, xml_escape, xml_text, Element};
use crate::model::Topic;

fn node(e: &Element) -> Topic {
    let rich = |kind: &str| {
        e.children_named("richcontent")
            .find(|r| r.attr("TYPE").is_some_and(|t| t.eq_ignore_ascii_case(kind)))
            .map(|r| r.all_text().trim().to_string())
    };
    let title = e.attr("TEXT").map(str::to_string).or_else(|| rich("NODE")).unwrap_or_default();
    let mut t = Topic::new(title);
    t.notes = rich("NOTE").filter(|n| !n.is_empty());
    t.collapsed = e.attr("FOLDED") == Some("true");
    t.children = e.children_named("node").map(node).collect();
    if t.children.is_empty() {
        t.collapsed = false;
    }
    t
}

pub fn import(src: &str) -> Result<Topic, String> {
    let map = parse_xml(src)?;
    if map.name != "map" {
        return Err("Not a FreeMind/Freeplane file".into());
    }
    map.child("node").map(node).ok_or_else(|| "The map has no central node".into())
}

pub fn export(root: &Topic) -> String {
    fn go(t: &Topic, depth: usize, out: &mut String) {
        let pad = "  ".repeat(depth + 1);
        out.push_str(&format!("{pad}<node TEXT=\"{}\"", xml_escape(&t.title)));
        if t.collapsed && !t.children.is_empty() {
            out.push_str(" FOLDED=\"true\"");
        }
        if t.children.is_empty() && t.notes.is_none() {
            out.push_str("/>\n");
            return;
        }
        out.push_str(">\n");
        if let Some(n) = &t.notes {
            out.push_str(&format!("{pad}  <richcontent TYPE=\"NOTE\"><html><head/><body>"));
            for line in n.lines() {
                out.push_str(&format!("<p>{}</p>", xml_text(line)));
            }
            out.push_str("</body></html></richcontent>\n");
        }
        for c in &t.children {
            go(c, depth + 1, out);
        }
        out.push_str(&format!("{pad}</node>\n"));
    }
    let mut out = String::from("<map version=\"1.0.1\">\n");
    go(root, 0, &mut out);
    out.push_str("</map>\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::io::test_util::sample;

    #[test]
    fn roundtrip() {
        let t = sample();
        let back = import(&export(&t)).unwrap();
        assert_eq!(back.shape(), t.shape());
        assert_eq!(back.children[0].notes, t.children[0].notes);
        assert!(back.children[0].children[0].collapsed);
    }
}
