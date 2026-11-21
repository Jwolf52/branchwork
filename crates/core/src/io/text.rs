//! Indented plain text: one topic per line, deeper indentation means child.
//! Tabs or spaces both work, and leading bullets (`-`, `*`, `+`, `•`) are dropped.

use super::wrap_roots;
use crate::model::Topic;

fn indent_width(line: &str) -> usize {
    line.chars().take_while(|c| c.is_whitespace()).map(|c| if c == '\t' { 4 } else { 1 }).sum()
}

fn strip_bullet(s: &str) -> &str {
    for b in ["- ", "* ", "+ ", "• "] {
        if let Some(rest) = s.strip_prefix(b) {
            return rest;
        }
    }
    s
}

pub fn import(src: &str, fallback_title: &str) -> Topic {
    let mut roots: Vec<Topic> = Vec::new();
    let mut stack: Vec<(usize, Topic)> = Vec::new();
    fn pop_into(stack: &mut Vec<(usize, Topic)>, roots: &mut Vec<Topic>) {
        let (_, t) = stack.pop().unwrap();
        match stack.last_mut() {
            Some((_, p)) => p.children.push(t),
            None => roots.push(t),
        }
    }
    for line in src.lines() {
        if line.trim().is_empty() {
            continue;
        }
        let ind = indent_width(line);
        let title = strip_bullet(line.trim()).trim();
        while stack.last().is_some_and(|(d, _)| *d >= ind) {
            pop_into(&mut stack, &mut roots);
        }
        stack.push((ind, Topic::new(title)));
    }
    while !stack.is_empty() {
        pop_into(&mut stack, &mut roots);
    }
    if roots.is_empty() {
        return Topic::new(fallback_title);
    }
    wrap_roots(roots, fallback_title)
}

pub fn export(root: &Topic) -> String {
    let mut out = String::new();
    root.walk(0, &mut |t, d| {
        out.push_str(&"\t".repeat(d));
        out.push_str(&t.title.replace('\n', " "));
        out.push('\n');
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::io::test_util::sample;

    #[test]
    fn roundtrip() {
        let t = sample();
        assert_eq!(import(&export(&t), "x").shape(), t.shape());
    }

    #[test]
    fn spaces_and_bullets() {
        let t = import("Root\n  - a\n      b\n  * c\n", "x");
        assert_eq!(t.shape(), "Root\n  a\n    b\n  c\n");
        let t = import("a\nb\n", "Doc");
        assert_eq!(t.shape(), "Doc\n  a\n  b\n");
    }
}
