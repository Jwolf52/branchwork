//! Branchwork's own format: `.bwmap`, plain JSON.

use serde::{Deserialize, Serialize};

use crate::model::{Document, Sheet};

const FORMAT: &str = "branchwork";
const VERSION: u32 = 1;

#[derive(Serialize, Deserialize)]
struct File {
    format: String,
    version: u32,
    sheets: Vec<Sheet>,
}

pub fn to_json(doc: &Document) -> String {
    let f = File { format: FORMAT.into(), version: VERSION, sheets: doc.sheets.clone() };
    serde_json::to_string_pretty(&f).expect("document serializes")
}

pub fn from_json(s: &str) -> Result<Document, String> {
    let f: File = serde_json::from_str(s).map_err(|e| format!("Not a Branchwork file: {e}"))?;
    if f.format != FORMAT {
        return Err("Not a Branchwork file".into());
    }
    if f.version > VERSION {
        return Err(format!("This file was made by a newer Branchwork (format {})", f.version));
    }
    if f.sheets.is_empty() {
        return Err("File has no sheets".into());
    }
    Ok(Document { sheets: f.sheets })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::io::test_util::sample;
    use crate::model::{Color, LayoutKind};

    #[test]
    fn roundtrip_keeps_everything() {
        let mut doc = Document::from_root(sample());
        doc.sheets[0].layout = LayoutKind::Tree;
        doc.sheets[0].root.style.fill = Some(Color::rgb(1, 2, 3));
        doc.sheets.push(Sheet::blank(2));
        let back = from_json(&to_json(&doc)).unwrap();
        assert_eq!(back, doc);
    }

    #[test]
    fn rejects_other_json() {
        assert!(from_json("{\"a\":1}").is_err());
    }
}
