//! Smoke tests for image export and saving through file paths.

use bw_core::export::{pdf, png, svg};
use bw_core::io::{open_path, save_path};
use bw_core::model::{Document, LayoutKind, Sheet, Topic};

fn sheet(layout: LayoutKind) -> Sheet {
    let mut design = Topic::new("Design");
    design.link = Some("[[Design Spec]]".into());
    let mut root = Topic::new("Central & <topic>").with_children(vec![
        Topic::new("Research").with_children(vec![Topic::new("Papers"), Topic::new("Interviews")]),
        design,
        Topic::new("Build\nand ship"),
        Topic::new("Café — résumé"),
    ]);
    root.children[1].collapsed = true;
    root.children[1].children.push(Topic::new("hidden"));
    let mut s = Sheet::new("Test", root);
    s.layout = layout;
    s
}

#[test]
fn svg_is_well_formed() {
    for l in LayoutKind::ALL {
        let s = svg::export_svg(&sheet(l));
        assert!(s.starts_with("<svg"));
        assert!(s.contains("Central &amp; &lt;topic&gt;"));
        assert!(!s.contains("hidden"), "collapsed children must not be drawn");
        bw_core::io::parse_xml(&s).expect("SVG parses as XML");
    }
}

#[test]
fn png_renders() {
    let bytes = png::export_png(&sheet(LayoutKind::MindMap), 1.0).unwrap();
    assert_eq!(&bytes[1..4], b"PNG");
    assert!(bytes.len() > 1000);
}

#[test]
fn pdf_structure() {
    let bytes = pdf::export_pdf(&sheet(LayoutKind::Tree));
    assert!(bytes.starts_with(b"%PDF-1.4"));
    assert!(bytes.ends_with(b"%%EOF\n"));
    let text = String::from_utf8_lossy(&bytes);
    // xref offset must point at the xref table.
    let start: usize = text.rsplit("startxref\n").next().unwrap().lines().next().unwrap().parse().unwrap();
    assert!(bytes[start..].starts_with(b"xref"));
    // Accented Latin text is encoded, not dropped.
    assert!(bytes.windows(4).any(|w| w == b"Caf\xe9"));
}

#[test]
fn save_and_open_every_format() {
    let dir = std::env::temp_dir().join(format!("bw-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let doc = Document { sheets: vec![sheet(LayoutKind::Logic)] };
    for ext in ["bwmap", "xmind", "md", "opml", "mm", "txt"] {
        let p = dir.join(format!("map.{ext}"));
        save_path(&p, &doc, 0).unwrap();
        let back = open_path(&p).unwrap_or_else(|e| panic!("{ext}: {e}"));
        assert_eq!(back.sheets[0].root.shape().replace("Build and ship", "Build\nand ship"),
                   doc.sheets[0].root.shape(), "{ext}");
    }
    for ext in ["svg", "png", "pdf"] {
        let p = dir.join(format!("map.{ext}"));
        save_path(&p, &doc, 0).unwrap();
        assert!(std::fs::metadata(&p).unwrap().len() > 100);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn rich_text_and_wikilink_export_to_svg_png_pdf() {
    let mut t1 = Topic::new("See [[Spec|Design Spec]] with **bold**, *italic*, `code`, <u>u</u>, ~~del~~, and ==hi==");
    t1.style.text_align = Some(bw_core::model::TextAlign::Left);
    t1.style.max_width = Some(220.0);

    let mut t2 = Topic::new("Whole Link");
    t2.link = Some("[[Whole Link]]".into());

    let root = Topic::new("Rich Map").with_children(vec![t1, t2]);
    let s = Sheet::new("Rich", root);

    let svg_str = svg::export_svg(&s);
    bw_core::io::parse_xml(&svg_str).expect("rich SVG parses as XML");
    assert!(svg_str.contains(r#"font-weight="bold""#));
    assert!(svg_str.contains(r#"font-style="italic""#));
    assert!(svg_str.contains(r#"font-family="monospace""#));
    assert!(svg_str.contains(r#"text-decoration="underline""#));
    assert!(svg_str.contains(r#"text-decoration="line-through""#));
    assert!(svg_str.contains("Design Spec"));
    assert!(svg_str.contains("Whole Link"));
    // Multiple <text> lines emitted for wrapped topic.
    assert!(svg_str.matches("<text ").count() >= 4, "expected wrapped lines in SVG:\n{svg_str}");

    let png_bytes = png::export_png(&s, 1.0).expect("rich SVG renders to PNG");
    assert_eq!(&png_bytes[1..4], b"PNG");

    let pdf_bytes = pdf::export_pdf(&s);
    let pdf_text = String::from_utf8_lossy(&pdf_bytes);
    assert!(pdf_text.contains("/BaseFont /Courier"));
    assert!(pdf_text.contains("/F5 "));
    assert!(pdf_text.contains("Design Spec"));
    let start: usize = pdf_text.rsplit("startxref\n").next().unwrap().lines().next().unwrap().parse().unwrap();
    assert!(pdf_bytes[start..].starts_with(b"xref"));
}
