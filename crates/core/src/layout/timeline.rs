//! Timelines.
//!
//! Down: a spine runs down from the central topic and main topics hang off
//! it, alternating right and left; their subtopics grow outwards.
//!
//! Across: main topics sit in a row to the right of the central topic, joined
//! one to the next. Each main topic's subtopics hang on a stem from its
//! centre, alternating above and below the row, and grow to the right.

use super::horizontal::{band, place_children, V_GAP};
use super::{Ctx, Link, Rect, Side};
use crate::model::Topic;

/// Spine to the near edge of a main topic.
const STUB: f32 = 48.0;
/// Below the central topic, before the first main topic.
const SPINE_TOP: f32 = 34.0;
/// Between main topics in the row.
const ROW_GAP: f32 = 56.0;
/// From the row to the nearest subtopic.
const ROW_TO_SUB: f32 = 22.0;
/// From a main topic's stem to its subtopics.
const STEM_TO_SUB: f32 = 30.0;
/// Between the subtrees of two main topics on the same side of the row.
const SUB_GAP: f32 = 28.0;

pub fn layout_down(ctx: &mut Ctx, root: &Topic) {
    let (w, h) = ctx.size(root);
    let rect = Rect::new(-w / 2.0, -h / 2.0, w, h);
    ctx.push(root, None, rect, 0, 0, Side::Center);

    let kids: Vec<&Topic> = Ctx::visible_children(root).iter().collect();
    let mut y = rect.bottom() + SPINE_TOP;
    for (i, c) in kids.iter().enumerate() {
        let b = band(ctx, c);
        let dir = if i % 2 == 0 { 1.0 } else { -1.0 };
        place_children(ctx, root, std::slice::from_ref(c), STUB * dir, y + b / 2.0, dir, 1, Some(i));
        ctx.set_link(&c.id, Link::Spine);
        y += b + V_GAP;
    }
}

pub fn layout_across(ctx: &mut Ctx, root: &Topic) {
    let (w, h) = ctx.size(root);
    let rect = Rect::new(-w / 2.0, -h / 2.0, w, h);
    ctx.push(root, None, rect, 0, 0, Side::Center);

    let kids: Vec<&Topic> = Ctx::visible_children(root).iter().collect();
    // The row is as tall as its tallest main topic; subtopics stay outside it
    // so they can never run into another main topic.
    let half_row = kids.iter().map(|c| ctx.size(c).1 / 2.0).fold(0.0, f32::max);
    // How far right each side of the row is already taken.
    let (mut above_right, mut below_right) = (f32::MIN, f32::MIN);
    let mut prev_right = rect.right();

    for (i, c) in kids.iter().enumerate() {
        let (cw, ch) = ctx.size(c);
        let up = i % 2 == 0;
        let subs: Vec<&Topic> = Ctx::visible_children(c).iter().collect();
        let taken = if up { above_right } else { below_right };
        let mut x = prev_right + ROW_GAP;
        if !subs.is_empty() {
            // The subtopics start at the stem (the topic's centre) + STEM_TO_SUB.
            x = x.max(taken + SUB_GAP - cw / 2.0 - STEM_TO_SUB);
        }
        let crect = Rect::new(x, -ch / 2.0, cw, ch);
        ctx.push(c, Some(root), crect, 1, i, if up { Side::Up } else { Side::Down });
        ctx.set_link(c.id.as_str(), Link::Chain { from: (prev_right, 0.0) });
        prev_right = crect.right();

        if subs.is_empty() {
            continue;
        }
        let first = ctx.out.len();
        let sub_x = crect.cx() + STEM_TO_SUB;
        // The first subtopic sits nearest the row.
        let mut edge = if up { -half_row - ROW_TO_SUB } else { half_row + ROW_TO_SUB };
        for s in &subs {
            let b = band(ctx, s);
            let cy = if up { edge - b / 2.0 } else { edge + b / 2.0 };
            place_children(ctx, c, std::slice::from_ref(s), sub_x, cy, 1.0, 2, Some(i));
            ctx.set_link(&s.id, Link::Stem);
            edge = if up { edge - b - V_GAP } else { edge + b + V_GAP };
        }
        let right = ctx.out[first..].iter().map(|n| n.rect.right()).fold(f32::MIN, f32::max);
        if up {
            above_right = right;
        } else {
            below_right = right;
        }
    }
}
