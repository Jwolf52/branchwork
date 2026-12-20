//! Renders a sample map in every layout to PNG, for checking the look.
//! Usage: cargo run -p bw-core --example render -- <output-dir>

use bw_core::export::png;
use bw_core::model::{BubbleShape, LayoutKind, Sheet, Topic};

fn main() {
    let out = std::path::PathBuf::from(std::env::args().nth(1).unwrap_or_else(|| ".".into()));
    let t = |s: &str| Topic::new(s);
    let mut root = t("Product launch").with_children(vec![
        t("Research").with_children(vec![t("User interviews"), t("Competitors"), t("Pricing")]),
        t("Design").with_children(vec![t("Wireframes"), t("Visual style")]),
        t("Build").with_children(vec![t("Backend"), t("Desktop app").with_children(vec![t("Windows"), t("Linux")])]),
        t("Marketing").with_children(vec![t("Website"), t("Newsletter")]),
        t("Support"),
    ]);
    root.children[0].children[0].notes = Some("Ten calls booked".into());
    root.children[1].link = Some("[[Design Spec]]".into());
    root.children[1].labels = vec!["v1".into()];
    root.children[3].collapsed = true;
    // A sheet showing every bubble shape and a recoloured branch.
    let mut shapes = t("Shapes").with_children(
        BubbleShape::ALL
            .iter()
            .map(|s| {
                let mut k = t(s.label()).with_children(vec![t("Subtopic")]);
                k.style.shape = Some(*s);
                k
            })
            .collect(),
    );
    shapes.style.shape = Some(BubbleShape::Double);
    shapes.children[1].style.line_color = Some(bw_core::Color::rgb(0x2a, 0x9d, 0x8f));

    let sheets = [
        (LayoutKind::MindMap, "Omarchy", &root),
        (LayoutKind::MindMap, "Matte", &root),
        (LayoutKind::Logic, "Paper", &root),
        (LayoutKind::Logic, "Midnight", &root),
        (LayoutKind::Tree, "Meadow", &root),
        (LayoutKind::TimelineDown, "Midnight", &root),
        (LayoutKind::TimelineAcross, "Midnight", &root),
        (LayoutKind::MindMap, "Paper", &shapes),
    ];
    for (i, (l, theme, root)) in sheets.into_iter().enumerate() {
        let mut s = Sheet::new("Sample", root.clone());
        s.layout = l;
        s.theme = theme.into();
        let bytes = png::export_png(&s, 1.0).expect("render");
        let p = out.join(format!("sample-{i}-{theme}.png"));
        std::fs::write(&p, bytes).unwrap();
        println!("{}", p.display());
    }
}
