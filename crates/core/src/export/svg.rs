use std::fmt::Write;

use crate::io::xml_escape;
use crate::model::{Color, Sheet};
use crate::scene::{Scene, Shape, LINE_HEIGHT};

fn paint(c: Color) -> String {
    if c.a == 0 {
        "none".into()
    } else if c.a == 255 {
        c.to_hex()
    } else {
        format!("rgba({},{},{},{:.3})", c.r, c.g, c.b, c.a as f32 / 255.0)
    }
}

pub fn scene_to_svg(scene: &Scene) -> String {
    let b = scene.bounds;
    let mut s = String::new();
    let _ = writeln!(
        s,
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w:.0}" height="{h:.0}" viewBox="{x:.1} {y:.1} {w:.1} {h:.1}" font-family="{f}">"#,
        x = b.x,
        y = b.y,
        w = b.w,
        h = b.h,
        f = super::FONT_FAMILY.replace('\'', "&apos;")
    );
    let _ = writeln!(
        s,
        r#"<rect x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}" fill="{}"/>"#,
        b.x,
        b.y,
        b.w,
        b.h,
        paint(scene.background)
    );
    for shape in &scene.shapes {
        match shape {
            Shape::Rect { rect, radius, fill, stroke, stroke_w } => {
                let _ = writeln!(
                    s,
                    r#"<rect x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}" rx="{:.1}" fill="{}" stroke="{}" stroke-width="{:.1}"/>"#,
                    rect.x,
                    rect.y,
                    rect.w,
                    rect.h,
                    radius,
                    paint(*fill),
                    paint(*stroke),
                    stroke_w
                );
            }
            Shape::Poly { points, fill, stroke, stroke_w } => {
                let pts: Vec<String> = points.iter().map(|(x, y)| format!("{x:.1},{y:.1}")).collect();
                let _ = writeln!(
                    s,
                    r#"<polygon points="{}" fill="{}" stroke="{}" stroke-width="{:.1}" stroke-linejoin="round"/>"#,
                    pts.join(" "),
                    paint(*fill),
                    paint(*stroke),
                    stroke_w
                );
            }
            Shape::Line { points, color, width } => {
                let pts: Vec<String> = points.iter().map(|(x, y)| format!("{x:.1},{y:.1}")).collect();
                let _ = writeln!(
                    s,
                    r#"<polyline points="{}" fill="none" stroke="{}" stroke-width="{:.1}" stroke-linecap="round" stroke-linejoin="round"/>"#,
                    pts.join(" "),
                    paint(*color),
                    width
                );
            }
            Shape::Cubic { p, color, width } => {
                let _ = writeln!(
                    s,
                    r#"<path d="M{:.1},{:.1} C{:.1},{:.1} {:.1},{:.1} {:.1},{:.1}" fill="none" stroke="{}" stroke-width="{:.1}" stroke-linecap="round"/>"#,
                    p[0].0,
                    p[0].1,
                    p[1].0,
                    p[1].1,
                    p[2].0,
                    p[2].1,
                    p[3].0,
                    p[3].1,
                    paint(*color),
                    width
                );
            }
            Shape::Text { cx, cy, lines, size, color, bold, italic } => {
                let lh = size * LINE_HEIGHT;
                let top = cy - lh * (lines.len() as f32 - 1.0) / 2.0;
                for (i, line) in lines.iter().enumerate() {
                    if line.is_empty() {
                        continue;
                    }
                    let _ = writeln!(
                        s,
                        r#"<text x="{:.1}" y="{:.1}" font-size="{:.1}" fill="{}" text-anchor="middle"{}{}>{}</text>"#,
                        cx,
                        top + i as f32 * lh + size * 0.35,
                        size,
                        paint(*color),
                        if *bold { r#" font-weight="bold""# } else { "" },
                        if *italic { r#" font-style="italic""# } else { "" },
                        xml_escape(line)
                    );
                }
            }
        }
    }
    s.push_str("</svg>\n");
    s
}

pub fn export_svg(sheet: &Sheet) -> String {
    scene_to_svg(&super::scene_for(sheet))
}
