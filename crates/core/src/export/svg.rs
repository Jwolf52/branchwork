use std::fmt::Write;

use crate::io::xml_escape;
use crate::layout::{ApproxMeasure, Measure};
use crate::model::{Color, Sheet, TextAlign};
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
            Shape::RichText { rect, cx, cy, lines, size, color, align } => {
                let lh = size * LINE_HEIGHT;
                let top = cy - lh * (lines.len() as f32 - 1.0) / 2.0;
                for (i, line) in lines.iter().enumerate() {
                    if line.spans.is_empty() {
                        continue;
                    }
                    let line_x = match align {
                        TextAlign::Left => rect.x,
                        TextAlign::Center => cx - line.width / 2.0,
                        TextAlign::Right => rect.right() - line.width,
                    };
                    let row_cy = top + i as f32 * lh;
                    let baseline_y = row_cy + size * 0.35;
                    let mut cur_x = line_x;
                    for sp in &line.spans {
                        let sw = ApproxMeasure.measure_span(&sp.text, *size, sp.style.bold, sp.style.italic, sp.style.code);
                        if sp.style.highlight || sp.style.code {
                            let bg = if sp.style.highlight {
                                "rgba(255,214,10,0.45)"
                            } else {
                                "rgba(128,128,128,0.22)"
                            };
                            let pad_x = if sp.style.code { 2.0 } else { 1.0 };
                            let rh = size * 1.12;
                            let _ = writeln!(
                                s,
                                r#"<rect x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}" rx="3.0" fill="{bg}"/>"#,
                                cur_x - pad_x,
                                row_cy - rh / 2.0,
                                sw + pad_x * 2.0,
                                rh,
                            );
                        }
                        cur_x += sw;
                    }
                    let _ = write!(
                        s,
                        r#"<text x="{:.1}" y="{:.1}" font-size="{:.1}" fill="{}">"#,
                        line_x,
                        baseline_y,
                        size,
                        paint(*color),
                    );
                    for sp in &line.spans {
                        if sp.text.is_empty() {
                            continue;
                        }
                        let mut attrs = String::new();
                        if sp.style.bold {
                            attrs.push_str(r#" font-weight="bold""#);
                        }
                        if sp.style.italic {
                            attrs.push_str(r#" font-style="italic""#);
                        }
                        if sp.style.code {
                            attrs.push_str(r#" font-family="monospace""#);
                        }
                        match (sp.style.underline, sp.style.strikethrough) {
                            (true, true) => attrs.push_str(r#" text-decoration="underline line-through""#),
                            (true, false) => attrs.push_str(r#" text-decoration="underline""#),
                            (false, true) => attrs.push_str(r#" text-decoration="line-through""#),
                            (false, false) => {}
                        }
                        if sp.text.starts_with(char::is_whitespace) || sp.text.ends_with(char::is_whitespace) {
                            attrs.push_str(r#" xml:space="preserve""#);
                        }
                        let _ = write!(s, "<tspan{attrs}>{}</tspan>", xml_escape(&sp.text));
                    }
                    s.push_str("</text>\n");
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
