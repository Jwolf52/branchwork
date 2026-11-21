//! Compatibility check for real .xmind files. Read-only on the inputs:
//! opens each file, writes a copy to the temp folder, reopens the copy and
//! compares. Prints counts only, never topic text.
//!
//! Usage: cargo run -p bw-core --example check_xmind -- <file.xmind>...

use bw_core::io::xmind;
use bw_core::model::Topic;

fn same_tree(a: &Topic, b: &Topic) -> bool {
    a.title == b.title
        && a.notes == b.notes
        && a.labels == b.labels
        && a.collapsed == b.collapsed
        && a.children.len() == b.children.len()
        && a.children.iter().zip(&b.children).all(|(x, y)| same_tree(x, y))
}

/// Counts XMind features Branchwork does not map (keys only, no content).
fn unsupported(bytes: &[u8]) -> String {
    use std::io::Read;
    let Ok(mut zip) = zip::ZipArchive::new(std::io::Cursor::new(bytes)) else { return String::new() };
    let mut s = String::new();
    let Ok(mut f) = zip.by_name("content.json") else { return " [legacy content.xml]".into() };
    let _ = f.read_to_string(&mut s);
    let v: serde_json::Value = serde_json::from_str(&s).unwrap_or_default();
    let mut counts: std::collections::BTreeMap<&str, usize> = Default::default();
    fn walk(v: &serde_json::Value, c: &mut std::collections::BTreeMap<&'static str, usize>) {
        match v {
            serde_json::Value::Object(m) => {
                for (k, val) in m {
                    let key: Option<&'static str> = match k.as_str() {
                        "relationships" => Some("relationships"),
                        "markers" => Some("markers"),
                        "image" => Some("images"),
                        "summaries" => Some("summaries"),
                        "boundaries" => Some("boundaries"),
                        "href" => Some("links"),
                        "callout" => Some("callouts"),
                        "position" => Some("free positions"),
                        _ => None,
                    };
                    if let Some(key) = key {
                        *c.entry(key).or_default() += val.as_array().map_or(1, |a| a.len());
                    }
                    walk(val, c);
                }
            }
            serde_json::Value::Array(a) => a.iter().for_each(|x| walk(x, c)),
            _ => {}
        }
    }
    walk(&v, &mut counts);
    if counts.is_empty() {
        return String::new();
    }
    let parts: Vec<String> = counts.iter().map(|(k, n)| format!("{n} {k}")).collect();
    format!("  [not kept: {}]", parts.join(", "))
}

fn main() {
    let mut failures = 0;
    for arg in std::env::args().skip(1) {
        let name = std::path::Path::new(&arg).file_name().unwrap().to_string_lossy().to_string();
        let bytes = match std::fs::read(&arg) {
            Ok(b) => b,
            Err(e) => {
                println!("FAIL  {name}: cannot read ({e})");
                failures += 1;
                continue;
            }
        };
        let doc = match xmind::read(&bytes) {
            Ok(d) => d,
            Err(e) => {
                println!("FAIL  {name}: {e}");
                failures += 1;
                continue;
            }
        };
        let topics: usize = doc.sheets.iter().map(|s| s.root.count()).sum();
        let notes: usize = doc
            .sheets
            .iter()
            .map(|s| {
                let mut n = 0;
                s.root.walk(0, &mut |t, _| n += t.notes.is_some() as usize);
                n
            })
            .sum();
        let copy = xmind::write(&doc).and_then(|b| xmind::read(&b));
        let ok = match &copy {
            Ok(c) => {
                c.sheets.len() == doc.sheets.len()
                    && c.sheets.iter().zip(&doc.sheets).all(|(a, b)| same_tree(&a.root, &b.root) && a.layout == b.layout)
            }
            Err(_) => false,
        };
        if !ok {
            failures += 1;
        }
        println!(
            "{}  {name}: {} sheet(s), {topics} topics, {notes} with notes, round-trip {}{}",
            if ok { "ok  " } else { "FAIL" },
            doc.sheets.len(),
            if ok { "identical" } else { "DIFFERS" },
            unsupported(&bytes)
        );
    }
    std::process::exit(if failures > 0 { 1 } else { 0 });
}
