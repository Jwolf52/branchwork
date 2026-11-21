//! Horizontal growth (right or left). Shared by the logic chart and both
//! halves of the mind map.

use super::{Ctx, Rect, Side};
use crate::model::Topic;

pub const V_GAP: f32 = 14.0;

pub fn h_gap(depth: usize) -> f32 {
    if depth == 0 {
        64.0
    } else {
        40.0
    }
}

/// Height of the band a subtree needs.
pub fn band(ctx: &Ctx, t: &Topic) -> f32 {
    let kids = Ctx::visible_children(t);
    let own = ctx.size(t).1;
    if kids.is_empty() {
        return own;
    }
    let sum: f32 = kids.iter().map(|c| band(ctx, c)).sum::<f32>() + V_GAP * (kids.len() - 1) as f32;
    own.max(sum)
}

/// Height of a list of sibling bands stacked with gaps.
pub fn stack(ctx: &Ctx, kids: &[&Topic]) -> f32 {
    if kids.is_empty() {
        return 0.0;
    }
    kids.iter().map(|c| band(ctx, c)).sum::<f32>() + V_GAP * (kids.len() - 1) as f32
}

/// Places `kids` stacked around `cy`, growing from `anchor_x` in `dir`
/// (+1 right, -1 left).
#[allow(clippy::too_many_arguments)]
pub fn place_children(
    ctx: &mut Ctx,
    parent: &Topic,
    kids: &[&Topic],
    anchor_x: f32,
    cy: f32,
    dir: f32,
    depth: usize,
    branch: Option<usize>,
) {
    let mut y = cy - stack(ctx, kids) / 2.0;
    for (i, c) in kids.iter().enumerate() {
        let b = band(ctx, c);
        let br = branch.unwrap_or(i);
        place(ctx, c, parent, anchor_x, y + b / 2.0, dir, depth, br);
        y += b + V_GAP;
    }
}

#[allow(clippy::too_many_arguments)]
fn place(ctx: &mut Ctx, t: &Topic, parent: &Topic, anchor_x: f32, cy: f32, dir: f32, depth: usize, branch: usize) {
    let (w, h) = ctx.size(t);
    let x = if dir > 0.0 { anchor_x } else { anchor_x - w };
    let rect = Rect::new(x, cy - h / 2.0, w, h);
    let side = if dir > 0.0 { Side::Right } else { Side::Left };
    ctx.push(t, Some(parent), rect, depth, branch, side);
    let kids: Vec<&Topic> = Ctx::visible_children(t).iter().collect();
    let next_anchor = if dir > 0.0 { rect.right() + h_gap(depth) } else { rect.x - h_gap(depth) };
    place_children(ctx, t, &kids, next_anchor, cy, dir, depth + 1, Some(branch));
}

pub fn layout_logic(ctx: &mut Ctx, root: &Topic) {
    let (w, h) = ctx.size(root);
    let rect = Rect::new(-w / 2.0, -h / 2.0, w, h);
    ctx.push(root, None, rect, 0, 0, Side::Center);
    let kids: Vec<&Topic> = Ctx::visible_children(root).iter().collect();
    place_children(ctx, root, &kids, rect.right() + h_gap(0), 0.0, 1.0, 1, None);
}
