//! Turns a laid-out sheet into simple drawing primitives. The canvas, SVG,
//! PNG and PDF all draw the same scene, so they always match.

use crate::layout::{Layout, Link, Node, Rect, Side};
use crate::model::{BubbleShape, Color, EdgeStyle, Sheet, Topic};
use crate::theme;

pub type Pt = (f32, f32);

#[derive(Clone, Debug)]
pub enum Shape {
    Rect { rect: Rect, radius: f32, fill: Color, stroke: Color, stroke_w: f32 },
    /// Closed convex polygon.
    Poly { points: Vec<Pt>, fill: Color, stroke: Color, stroke_w: f32 },
    Line { points: Vec<Pt>, color: Color, width: f32 },
    Cubic { p: [Pt; 4], color: Color, width: f32 },
    /// Text centred on (cx, cy). Lines are spaced `size * LINE_HEIGHT`.
    Text { cx: f32, cy: f32, lines: Vec<String>, size: f32, color: Color, bold: bool, italic: bool },
}

pub const LINE_HEIGHT: f32 = 1.25;

#[derive(Clone, Debug)]
pub struct Scene {
    pub background: Color,
    pub shapes: Vec<Shape>,
    pub bounds: Rect,
    /// Index into `shapes` where topic shapes start (edges come first).
    pub topics_start: usize,
}

pub fn build(sheet: &Sheet, layout: &Layout) -> Scene {
    let theme = theme::by_name(&sheet.theme);
    let topic = |id: &str| sheet.root.find(id);
    let lines = theme::line_colors(&sheet.root);
    let resolve = |t: &Topic, n: &Node| theme.resolve(&theme::effective_style(t, &lines), n.depth, n.branch);
    let mut shapes = Vec::new();

    // Edges first so boxes sit on top.
    for n in &layout.nodes {
        let (Some(pid), Some(t)) = (&n.parent, topic(&n.id)) else { continue };
        let (Some(pn), Some(pt)) = (layout.node(pid), topic(pid)) else { continue };
        let pr = resolve(pt, pn);
        let cr = resolve(t, n);
        let color = cr.branch;
        let width = if n.depth == 1 { theme.line_width * 1.5 } else { theme.line_width };
        let style = pt.style.line_style.unwrap_or(sheet.edge_style);
        let (p, c) = (pn.rect, n.rect);
        let py = |r: &Rect, underline: bool| if underline { r.bottom() } else { r.cy() };
        let near_x = |c: &Rect| if c.cx() >= p.cx() { c.x } else { c.right() };
        let shape = match n.link {
            Link::Spine => {
                let y = py(&c, cr.underline);
                Shape::Line { points: vec![(p.cx(), p.bottom()), (p.cx(), y), (near_x(&c), y)], color, width }
            }
            Link::Chain { from } => {
                Shape::Line { points: vec![(from.0, c.cy()), (c.x, c.cy())], color, width }
            }
            Link::Stem => {
                let sy = if c.cy() < p.cy() { p.y } else { p.bottom() };
                let y = py(&c, cr.underline);
                Shape::Line { points: vec![(p.cx(), sy), (p.cx(), y), (c.x, y)], color, width }
            }
            Link::Auto => {
                let (s, e) = match n.side {
                    Side::Right => ((p.right(), py(&p, pr.underline)), (c.x, py(&c, cr.underline))),
                    Side::Left => ((p.x, py(&p, pr.underline)), (c.right(), py(&c, cr.underline))),
                    Side::Down | Side::Center => ((p.cx(), p.bottom()), (c.cx(), c.y)),
                    Side::Up => ((p.cx(), p.y), (c.cx(), c.bottom())),
                };
                edge(s, e, style, matches!(n.side, Side::Down | Side::Up), color, width)
            }
        };
        shapes.push(shape);
    }

    let topics_start = shapes.len();
    for n in &layout.nodes {
        let Some(t) = topic(&n.id) else { continue };
        let r = resolve(t, n);
        let rect = n.rect;
        push_bubble(&mut shapes, rect, &r, n.depth, &theme);
        push_topic_text(&mut shapes, t, rect, &r);

        if n.folded_children > 0 {
            // A small badge with the number of hidden topics, on the outer edge.
            let (bx, by) = crate::layout::junction(n, sheet.layout);
            let br = 9.0;
            shapes.push(Shape::Rect {
                rect: Rect::new(bx - br, by - br, br * 2.0, br * 2.0),
                radius: br,
                fill: theme.background,
                stroke: r.branch,
                stroke_w: 1.5,
            });
            shapes.push(Shape::Text {
                cx: bx,
                cy: by,
                lines: vec![n.folded_children.to_string()],
                size: 10.0,
                color: r.branch,
                bold: true,
                italic: false,
            });
        }
    }

    Scene { background: theme.background, shapes, bounds: layout.bounds.expand(24.0), topics_start }
}

/// The outline behind a topic's text, in its bubble shape.
fn push_bubble(shapes: &mut Vec<Shape>, rect: Rect, r: &theme::Resolved, depth: usize, theme: &theme::Theme) {
    let (fill, stroke, stroke_w) = (r.fill, r.border, theme.border_width);
    let base_radius = if depth == 0 { theme.radius * 1.5 } else { theme.radius };
    let rounded = |rect: Rect, radius: f32| Shape::Rect { rect, radius: radius.min(rect.h / 2.0), fill, stroke, stroke_w };
    let poly = |points: Vec<Pt>| Shape::Poly { points, fill, stroke, stroke_w };
    let (x0, y0, x1, y1, cx, cy) = (rect.x, rect.y, rect.right(), rect.bottom(), rect.cx(), rect.cy());
    match r.shape {
        BubbleShape::Rounded => shapes.push(rounded(rect, base_radius)),
        BubbleShape::Rectangle => shapes.push(rounded(rect, 0.0)),
        BubbleShape::Capsule => shapes.push(rounded(rect, rect.h / 2.0)),
        BubbleShape::Double => {
            shapes.push(rounded(rect, base_radius));
            let inner = rect.expand(-4.0);
            // On a box filled with its own border colour, use the text colour
            // so the inner ring shows.
            let ring = if fill.a > 0 && fill == stroke { r.text } else { stroke };
            shapes.push(Shape::Rect {
                rect: inner,
                radius: (base_radius - 3.0).max(0.0).min(inner.h / 2.0),
                fill: Color::TRANSPARENT,
                stroke: ring,
                stroke_w: stroke_w * 1.4,
            });
        }
        BubbleShape::Ellipse => {
            let (a, b) = (rect.w / 2.0, rect.h / 2.0);
            let pts = (0..48)
                .map(|i| {
                    let t = i as f32 / 48.0 * std::f32::consts::TAU;
                    (cx + a * t.cos(), cy + b * t.sin())
                })
                .collect();
            shapes.push(poly(pts));
        }
        BubbleShape::Diamond => shapes.push(poly(vec![(cx, y0), (x1, cy), (cx, y1), (x0, cy)])),
        BubbleShape::Hexagon => {
            let i = (rect.h * 0.35).min(rect.w / 4.0);
            shapes.push(poly(vec![(x0 + i, y0), (x1 - i, y0), (x1, cy), (x1 - i, y1), (x0 + i, y1), (x0, cy)]));
        }
        BubbleShape::Underline => shapes.push(Shape::Line {
            points: vec![(x0, y1), (x1, y1)],
            color: r.branch,
            width: theme.line_width,
        }),
        BubbleShape::TextOnly => {}
    }
}

fn push_topic_text(shapes: &mut Vec<Shape>, t: &Topic, rect: Rect, r: &theme::Resolved) {
    let label_h = if t.labels.is_empty() { 0.0 } else { 18.0 };
    let has_link = t.has_link();
    let text_cx = if has_link { rect.cx() - crate::layout::LINK_BADGE_PAD * 0.45 } else { rect.cx() };
    let lines: Vec<String> =
        if t.title.is_empty() { vec![String::new()] } else { t.title.split('\n').map(str::to_string).collect() };
    shapes.push(Shape::Text {
        cx: text_cx,
        cy: rect.y + (rect.h - label_h) / 2.0,
        lines,
        size: r.font_size,
        color: r.text,
        bold: r.bold,
        italic: r.italic,
    });
    if has_link {
        // Vector ↗ link badge so canvas, SVG, PNG, and PDF all render it crisply.
        let b = crate::layout::link_badge_rect(rect, !t.labels.is_empty());
        let bg = Color { r: r.text.r, g: r.text.g, b: r.text.b, a: 36 };
        let ring = Color { r: r.text.r, g: r.text.g, b: r.text.b, a: 120 };
        shapes.push(Shape::Rect { rect: b, radius: 3.0, fill: bg, stroke: ring, stroke_w: 1.0 });
        let m = 4.2;
        let (x0, y0, x1, y1) = (b.x + m, b.y + m, b.right() - m, b.bottom() - m);
        shapes.push(Shape::Line { points: vec![(x0, y1), (x1, y0)], color: r.text, width: 1.4 });
        shapes.push(Shape::Line {
            points: vec![(x1 - 4.0, y0), (x1, y0), (x1, y0 + 4.0)],
            color: r.text,
            width: 1.4,
        });
    }
    if !t.labels.is_empty() {
        shapes.push(Shape::Text {
            cx: rect.cx(),
            cy: rect.bottom() - label_h / 2.0 - 3.0,
            lines: vec![t.labels.join("  ·  ")],
            size: 11.0,
            color: r.text,
            bold: false,
            italic: true,
        });
    }
    if t.notes.is_some() {
        // Small corner dot marks a topic with notes.
        let d = 3.5;
        shapes.push(Shape::Rect {
            rect: Rect::new(rect.right() - 2.0 * d - 4.0, rect.y + 4.0, 2.0 * d, 2.0 * d),
            radius: d,
            fill: r.text,
            stroke: Color::TRANSPARENT,
            stroke_w: 0.0,
        });
    }
}

fn edge(s: Pt, e: Pt, style: EdgeStyle, vertical: bool, color: Color, width: f32) -> Shape {
    match style {
        EdgeStyle::Straight => Shape::Line { points: vec![s, e], color, width },
        EdgeStyle::Curved => {
            let p = if vertical {
                let my = (s.1 + e.1) / 2.0;
                [s, (s.0, my), (e.0, my), e]
            } else {
                let mx = (s.0 + e.0) / 2.0;
                [s, (mx, s.1), (mx, e.1), e]
            };
            Shape::Cubic { p, color, width }
        }
        EdgeStyle::Elbow => {
            let points = if vertical {
                let my = (s.1 + e.1) / 2.0;
                vec![s, (s.0, my), (e.0, my), e]
            } else {
                let mx = s.0 + (e.0 - s.0) * 0.35;
                vec![s, (mx, s.1), (mx, e.1), e]
            };
            Shape::Line { points, color, width }
        }
    }
}
