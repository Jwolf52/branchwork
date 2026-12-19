//! Markdown outlines. Headings and nested lists become topics; paragraphs
//! under a heading become that topic's notes.
//!
//! Export writes the central topic as `#`, the next two levels as `##` and
//! `###`, and anything deeper as nested bullet lists.

use pulldown_cmark::{Event, Parser, Tag, TagEnd};

use super::wrap_roots;
use crate::model::Topic;

struct Entry {
    depth: usize,
    title: String,
    notes: String,
}

enum Target {
    None,
    Title(usize),
    Notes(usize),
}

pub fn import(src: &str, fallback_title: &str) -> Topic {
    let mut entries: Vec<Entry> = Vec::new();
    let mut target = Target::None;
    let mut heading = 0usize;
    let mut list_depth = 0usize;

    for ev in Parser::new(src) {
        match ev {
            Event::Start(Tag::Heading { level, .. }) => {
                let lvl = level as usize;
                entries.push(Entry { depth: lvl, title: String::new(), notes: String::new() });
                target = Target::Title(entries.len() - 1);
            }
            Event::End(TagEnd::Heading(level)) => {
                heading = level as usize;
                target = Target::None;
            }
            Event::Start(Tag::List(_)) => {
                list_depth += 1;
                target = Target::None;
            }
            Event::End(TagEnd::List(_)) => list_depth = list_depth.saturating_sub(1),
            Event::Start(Tag::Item) => {
                entries.push(Entry { depth: heading + list_depth, title: String::new(), notes: String::new() });
                target = Target::Title(entries.len() - 1);
            }
            Event::End(TagEnd::Item) => target = Target::None,
            Event::Start(Tag::Paragraph) if list_depth == 0 => {
                if let Some(i) = entries.len().checked_sub(1) {
                    if !entries[i].notes.is_empty() {
                        entries[i].notes.push_str("\n\n");
                    }
                    target = Target::Notes(i);
                }
            }
            Event::End(TagEnd::Paragraph) if list_depth == 0 => target = Target::None,
            Event::Text(t) | Event::Code(t) => match target {
                Target::Title(i) => entries[i].title.push_str(&t),
                Target::Notes(i) => entries[i].notes.push_str(&t),
                Target::None => {}
            },
            Event::SoftBreak | Event::HardBreak => match target {
                Target::Title(i) => entries[i].title.push(' '),
                Target::Notes(i) => entries[i].notes.push('\n'),
                Target::None => {}
            },
            _ => {}
        }
    }

    // Build the tree from (depth, topic) pairs.
    let mut roots: Vec<Topic> = Vec::new();
    let mut stack: Vec<(usize, Topic)> = Vec::new();
    fn pop_into(stack: &mut Vec<(usize, Topic)>, roots: &mut Vec<Topic>) {
        let (_, t) = stack.pop().unwrap();
        match stack.last_mut() {
            Some((_, p)) => p.children.push(t),
            None => roots.push(t),
        }
    }
    for e in entries {
        let mut t = Topic::new(e.title.trim());
        let notes = e.notes.trim();
        if !notes.is_empty() {
            t.notes = Some(notes.to_string());
        }
        while stack.last().is_some_and(|(d, _)| *d >= e.depth) {
            pop_into(&mut stack, &mut roots);
        }
        stack.push((e.depth, t));
    }
    while !stack.is_empty() {
        pop_into(&mut stack, &mut roots);
    }
    if roots.is_empty() {
        return Topic::new(fallback_title);
    }
    wrap_roots(roots, fallback_title)
}

/// True if pasted text should be read as Markdown rather than indented text:
/// it has an ATX heading (`#` to `######` followed by a space).
pub fn looks_like_markdown(src: &str) -> bool {
    src.lines().any(|l| {
        let l = l.trim_start();
        let hashes = l.chars().take_while(|c| *c == '#').count();
        (1..=6).contains(&hashes) && l[hashes..].starts_with([' ', '\t'])
    })
}

/// One line of Markdown-safe text (special characters backslash-escaped).
fn one_line(s: &str) -> String {
    let joined = s.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out = String::with_capacity(joined.len());
    for c in joined.chars() {
        if matches!(c, '\\' | '`' | '*' | '_' | '[' | ']' | '<' | '>' | '#' | '|' | '~') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

pub fn export(root: &Topic) -> String {
    fn go(t: &Topic, depth: usize, out: &mut String) {
        if depth <= 2 {
            out.push_str(&format!("{} {}\n\n", "#".repeat(depth + 1), one_line(&t.title)));
            if let Some(n) = &t.notes {
                out.push_str(n.trim());
                out.push_str("\n\n");
            }
        } else {
            out.push_str(&format!("{}- {}\n", "  ".repeat(depth - 3), one_line(&t.title)));
        }
        for c in &t.children {
            go(c, depth + 1, out);
        }
        if depth == 2 && !t.children.is_empty() {
            out.push('\n');
        }
    }
    let mut out = String::new();
    go(root, 0, &mut out);
    out.trim_end().to_string() + "\n"
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::io::test_util::sample;

    #[test]
    fn roundtrip() {
        let mut deep = sample();
        deep.children[0].children[0].children[0].children = vec![Topic::new("Fourth level")];
        let back = import(&export(&deep), "x");
        assert_eq!(back.shape(), deep.shape());
        assert_eq!(back.children[0].notes.as_deref(), Some("Line one\nLine two"));
    }

    #[test]
    fn detects_markdown() {
        assert!(looks_like_markdown("# Garden\n\n## Veg\n- Tomatoes\n"));
        assert!(looks_like_markdown("intro\n  ## Branch\n"));
        assert!(!looks_like_markdown("Root\n\tChild\n  - bullet\n"));
        assert!(!looks_like_markdown("#hashtag\n####### seven\n"));
    }

    #[test]
    fn skill_format() {
        let src = "# Garden Plan\n\n## Vegetables\nSpring planting only.\n- Tomatoes\n  - Cherry\n  - Roma\n- Lettuce\n\n## Tools\n- Hoe\n- Watering can\n";
        let t = import(src, "x");
        assert_eq!(
            t.shape(),
            "Garden Plan\n  Vegetables\n    Tomatoes\n      Cherry\n      Roma\n    Lettuce\n  Tools\n    Hoe\n    Watering can\n"
        );
        assert_eq!(t.children[0].notes.as_deref(), Some("Spring planting only."));
    }

    #[test]
    fn plain_list_and_multiple_headings() {
        let t = import("- a\n  - b\n- c\n", "Doc");
        assert_eq!(t.shape(), "Doc\n  a\n    b\n  c\n");
        let t = import("# One\n## Two\n# Three\n", "Doc");
        assert_eq!(t.shape(), "Doc\n  One\n    Two\n  Three\n");
        let t = import("# Root\n\nIntro text.\n\n- x\n- y\n", "Doc");
        assert_eq!(t.shape(), "Root\n  x\n  y\n");
        assert_eq!(t.notes.as_deref(), Some("Intro text."));
    }
}
