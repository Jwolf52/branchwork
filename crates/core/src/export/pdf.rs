//! A small vector PDF writer: one page sized to the map, the 14 standard
//! fonts (Helvetica family), no external dependencies.

use std::fmt::Write as _;

use crate::model::{Color, Sheet, TextAlign};
use crate::scene::{Scene, Shape, LINE_HEIGHT};

/// Unicode to WinAnsi. Characters outside it become '?'.
fn win_ansi(c: char) -> u8 {
    match c {
        '€' => 0x80,
        '…' => 0x85,
        '‘' => 0x91,
        '’' => 0x92,
        '“' => 0x93,
        '”' => 0x94,
        '•' => 0x95,
        '–' => 0x96,
        '—' => 0x97,
        c if (c as u32) < 0x80 || (0xA0..=0xFF).contains(&(c as u32)) => c as u32 as u8,
        _ => b'?',
    }
}

fn pdf_string(s: &str, out: &mut Vec<u8>) {
    out.push(b'(');
    for c in s.chars() {
        let b = win_ansi(c);
        if matches!(b, b'(' | b')' | b'\\') {
            out.push(b'\\');
        }
        out.push(b);
    }
    out.push(b')');
}

/// Rough Helvetica/Courier advance width per character, as a fraction of font size.
fn text_width(s: &str, size: f32, bold: bool) -> f32 {
    let w: f32 = s
        .chars()
        .map(|c| match c {
            'i' | 'j' | 'l' | '\'' | '.' | ',' | ':' | ';' | '!' | '|' => 0.24,
            'f' | 't' | 'r' | 'I' | ' ' | '(' | ')' => 0.31,
            'm' | 'w' | 'M' | 'W' => 0.84,
            c if c.is_ascii_uppercase() => 0.68,
            c if c.is_ascii_digit() => 0.556,
            _ => 0.53,
        })
        .sum();
    w * size * if bold { 1.06 } else { 1.0 }
}

fn span_width(s: &str, size: f32, bold: bool, italic: bool, code: bool) -> f32 {
    if code {
        s.chars().count() as f32 * size * 0.60
    } else {
        text_width(s, size, bold) * if italic { 1.02 } else { 1.0 }
    }
}

struct Page {
    ops: Vec<u8>,
    ox: f32,
    oy: f32,
    h: f32,
}

impl Page {
    fn op(&mut self, s: &str) {
        self.ops.extend_from_slice(s.as_bytes());
        self.ops.push(b'\n');
    }
    /// Map coords to PDF coords (origin bottom-left).
    fn p(&self, x: f32, y: f32) -> (f32, f32) {
        (x - self.ox, self.h - (y - self.oy))
    }
    fn fill(&mut self, c: Color) {
        self.op(&format!("{:.3} {:.3} {:.3} rg", c.r as f32 / 255.0, c.g as f32 / 255.0, c.b as f32 / 255.0));
    }
    fn stroke(&mut self, c: Color, w: f32) {
        self.op(&format!(
            "{:.3} {:.3} {:.3} RG {:.2} w 1 J 1 j",
            c.r as f32 / 255.0,
            c.g as f32 / 255.0,
            c.b as f32 / 255.0,
            w
        ));
    }
}

pub fn scene_to_pdf(scene: &Scene) -> Vec<u8> {
    let b = scene.bounds;
    let mut pg = Page { ops: Vec::new(), ox: b.x, oy: b.y, h: b.h };
    pg.fill(scene.background);
    pg.op(&format!("0 0 {:.1} {:.1} re f", b.w, b.h));

    for shape in &scene.shapes {
        match shape {
            Shape::Rect { rect, radius, fill, stroke, stroke_w } => {
                let has_fill = fill.a > 0;
                let has_stroke = stroke.a > 0 && *stroke_w > 0.0;
                if !has_fill && !has_stroke {
                    continue;
                }
                if has_fill {
                    pg.fill(*fill);
                }
                if has_stroke {
                    pg.stroke(*stroke, *stroke_w);
                }
                let r = radius.min(rect.w / 2.0).min(rect.h / 2.0);
                let k = 0.5523 * r;
                let (x0, y0, x1, y1) = (rect.x, rect.y, rect.right(), rect.bottom());
                let mut d = String::new();
                let mv = |pg: &Page, d: &mut String, x, y, op: &str| {
                    let (a, b) = pg.p(x, y);
                    let _ = write!(d, "{a:.2} {b:.2} {op} ");
                };
                let cv = |pg: &Page, d: &mut String, pts: [(f32, f32); 3]| {
                    for (x, y) in pts {
                        let (a, b) = pg.p(x, y);
                        let _ = write!(d, "{a:.2} {b:.2} ");
                    }
                    d.push_str("c ");
                };
                mv(&pg, &mut d, x0 + r, y0, "m");
                mv(&pg, &mut d, x1 - r, y0, "l");
                cv(&pg, &mut d, [(x1 - r + k, y0), (x1, y0 + r - k), (x1, y0 + r)]);
                mv(&pg, &mut d, x1, y1 - r, "l");
                cv(&pg, &mut d, [(x1, y1 - r + k), (x1 - r + k, y1), (x1 - r, y1)]);
                mv(&pg, &mut d, x0 + r, y1, "l");
                cv(&pg, &mut d, [(x0 + r - k, y1), (x0, y1 - r + k), (x0, y1 - r)]);
                mv(&pg, &mut d, x0, y0 + r, "l");
                cv(&pg, &mut d, [(x0, y0 + r - k), (x0 + r - k, y0), (x0 + r, y0)]);
                d.push_str(match (has_fill, has_stroke) {
                    (true, true) => "b",
                    (true, false) => "f",
                    _ => "s",
                });
                pg.op(&d);
            }
            Shape::Poly { points, fill, stroke, stroke_w } => {
                let has_fill = fill.a > 0;
                let has_stroke = stroke.a > 0 && *stroke_w > 0.0;
                if !has_fill && !has_stroke {
                    continue;
                }
                if has_fill {
                    pg.fill(*fill);
                }
                if has_stroke {
                    pg.stroke(*stroke, *stroke_w);
                }
                let mut d = String::new();
                for (i, (x, y)) in points.iter().enumerate() {
                    let (a, b) = pg.p(*x, *y);
                    let _ = write!(d, "{a:.2} {b:.2} {} ", if i == 0 { "m" } else { "l" });
                }
                // Close the path, then fill and/or stroke it.
                d.push_str(match (has_fill, has_stroke) {
                    (true, true) => "b",
                    (true, false) => "h f",
                    _ => "s",
                });
                pg.op(&d);
            }
            Shape::Line { points, color, width } => {
                pg.stroke(*color, *width);
                let mut d = String::new();
                for (i, (x, y)) in points.iter().enumerate() {
                    let (a, b) = pg.p(*x, *y);
                    let _ = write!(d, "{a:.2} {b:.2} {} ", if i == 0 { "m" } else { "l" });
                }
                d.push('S');
                pg.op(&d);
            }
            Shape::Cubic { p, color, width } => {
                pg.stroke(*color, *width);
                let q: Vec<(f32, f32)> = p.iter().map(|(x, y)| pg.p(*x, *y)).collect();
                pg.op(&format!(
                    "{:.2} {:.2} m {:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c S",
                    q[0].0, q[0].1, q[1].0, q[1].1, q[2].0, q[2].1, q[3].0, q[3].1
                ));
            }
            Shape::Text { cx, cy, lines, size, color, bold, italic } => {
                let font = match (bold, italic) {
                    (false, false) => "F1",
                    (true, false) => "F2",
                    (false, true) => "F3",
                    (true, true) => "F4",
                };
                pg.fill(*color);
                let lh = size * LINE_HEIGHT;
                let top = cy - lh * (lines.len() as f32 - 1.0) / 2.0;
                for (i, line) in lines.iter().enumerate() {
                    if line.is_empty() {
                        continue;
                    }
                    let w = text_width(line, *size, *bold);
                    let (x, y) = pg.p(cx - w / 2.0, top + i as f32 * lh + size * 0.35);
                    pg.ops.extend_from_slice(format!("BT /{font} {size:.1} Tf {x:.2} {y:.2} Td ").as_bytes());
                    pdf_string(line, &mut pg.ops);
                    pg.ops.extend_from_slice(b" Tj ET\n");
                }
            }
            Shape::RichText { rect, cx, cy, lines, size, color, align } => {
                let lh = size * LINE_HEIGHT;
                let top = cy - lh * (lines.len() as f32 - 1.0) / 2.0;
                for (i, line) in lines.iter().enumerate() {
                    if line.spans.is_empty() {
                        continue;
                    }
                    let widths: Vec<f32> = line
                        .spans
                        .iter()
                        .map(|sp| span_width(&sp.text, *size, sp.style.bold, sp.style.italic, sp.style.code))
                        .collect();
                    let line_w: f32 = widths.iter().sum();
                    let line_x = match align {
                        TextAlign::Left => rect.x,
                        TextAlign::Center => cx - line_w / 2.0,
                        TextAlign::Right => rect.right() - line_w,
                    };
                    let row_cy = top + i as f32 * lh;
                    let baseline_y = row_cy + size * 0.35;

                    // 1. Highlight and inline code background rects.
                    let mut cur_x = line_x;
                    for (sp, &sw) in line.spans.iter().zip(&widths) {
                        if sp.style.highlight || sp.style.code {
                            if sp.style.highlight {
                                pg.fill(Color::rgb(255, 235, 130));
                            } else {
                                pg.fill(Color::rgb(220, 224, 230));
                            }
                            let pad_x = if sp.style.code { 2.0 } else { 1.0 };
                            let rh = size * 1.12;
                            let (rx, ry) = pg.p(cur_x - pad_x, row_cy + rh / 2.0);
                            pg.op(&format!("{rx:.2} {ry:.2} {:.2} {:.2} re f", sw + pad_x * 2.0, rh));
                        }
                        cur_x += sw;
                    }

                    // 2. Text runs.
                    pg.fill(*color);
                    let mut cur_x = line_x;
                    for (sp, &sw) in line.spans.iter().zip(&widths) {
                        if !sp.text.is_empty() {
                            let font = if sp.style.code {
                                "F5"
                            } else {
                                match (sp.style.bold, sp.style.italic) {
                                    (false, false) => "F1",
                                    (true, false) => "F2",
                                    (false, true) => "F3",
                                    (true, true) => "F4",
                                }
                            };
                            let (x, y) = pg.p(cur_x, baseline_y);
                            pg.ops.extend_from_slice(format!("BT /{font} {size:.1} Tf {x:.2} {y:.2} Td ").as_bytes());
                            pdf_string(&sp.text, &mut pg.ops);
                            pg.ops.extend_from_slice(b" Tj ET\n");
                        }
                        cur_x += sw;
                    }

                    // 3. Underline and strikethrough strokes.
                    let deco_w = (size * 0.075).max(0.8);
                    let mut cur_x = line_x;
                    for (sp, &sw) in line.spans.iter().zip(&widths) {
                        if sp.style.underline {
                            let (x0, y) = pg.p(cur_x, baseline_y + size * 0.14);
                            let (x1, _) = pg.p(cur_x + sw, baseline_y + size * 0.14);
                            pg.stroke(*color, deco_w);
                            pg.op(&format!("{x0:.2} {y:.2} m {x1:.2} {y:.2} l S"));
                        }
                        if sp.style.strikethrough {
                            let (x0, y) = pg.p(cur_x, baseline_y - size * 0.28);
                            let (x1, _) = pg.p(cur_x + sw, baseline_y - size * 0.28);
                            pg.stroke(*color, deco_w);
                            pg.op(&format!("{x0:.2} {y:.2} m {x1:.2} {y:.2} l S"));
                        }
                        cur_x += sw;
                    }
                }
            }
        }
    }

    // Assemble the file.
    let fonts = ["Helvetica", "Helvetica-Bold", "Helvetica-Oblique", "Helvetica-BoldOblique", "Courier"];
    let mut objects: Vec<Vec<u8>> = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
        format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {:.1} {:.1}] /Contents 4 0 R \
             /Resources << /Font << /F1 5 0 R /F2 6 0 R /F3 7 0 R /F4 8 0 R /F5 9 0 R >> >> >>",
            b.w, b.h
        )
        .into_bytes(),
    ];
    let mut content = format!("<< /Length {} >>\nstream\n", pg.ops.len()).into_bytes();
    content.extend_from_slice(&pg.ops);
    content.extend_from_slice(b"endstream");
    objects.push(content);
    for f in fonts {
        objects.push(
            format!("<< /Type /Font /Subtype /Type1 /BaseFont /{f} /Encoding /WinAnsiEncoding >>").into_bytes(),
        );
    }

    let mut out = b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let mut offsets = Vec::new();
    for (i, obj) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n", i + 1).as_bytes());
        out.extend_from_slice(obj);
        out.extend_from_slice(b"\nendobj\n");
    }
    let xref = out.len();
    let mut tail = format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1);
    for o in offsets {
        let _ = writeln!(tail, "{o:010} 00000 n ");
    }
    let _ = write!(tail, "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", objects.len() + 1);
    out.extend_from_slice(tail.as_bytes());
    out
}

pub fn export_pdf(sheet: &Sheet) -> Vec<u8> {
    scene_to_pdf(&super::scene_for(sheet))
}
