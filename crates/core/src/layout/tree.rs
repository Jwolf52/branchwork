//! Downward tree (org chart): children side by side under their parent.

use super::{Ctx, Rect, Side};
use crate::model::Topic;

const H_GAP: f32 = 22.0;
const V_GAP: f32 = 44.0;

fn band(ctx: &Ctx, t: &Topic) -> f32 {
    let kids = Ctx::visible_children(t);
    let own = ctx.size(t).0;
    if kids.is_empty() {
        return own;
    }
    let sum: f32 = kids.iter().map(|c| band(ctx, c)).sum::<f32>() + H_GAP * (kids.len() - 1) as f32;
    own.max(sum)
}

pub fn layout(ctx: &mut Ctx, root: &Topic) {
    place(ctx, root, None, 0.0, 0.0, 0, 0);
}

fn place(ctx: &mut Ctx, t: &Topic, parent: Option<&Topic>, cx: f32, top: f32, depth: usize, branch: usize) {
    let (w, h) = ctx.size(t);
    let rect = Rect::new(cx - w / 2.0, top, w, h);
    let side = if depth == 0 { Side::Center } else { Side::Down };
    ctx.push(t, parent, rect, depth, branch, side);

    let kids = Ctx::visible_children(t);
    if kids.is_empty() {
        return;
    }
    let bands: Vec<f32> = kids.iter().map(|c| band(ctx, c)).collect();
    let total = bands.iter().sum::<f32>() + H_GAP * (kids.len() - 1) as f32;
    let mut x = cx - total / 2.0;
    for (i, (c, b)) in kids.iter().zip(bands).enumerate() {
        let br = if depth == 0 { i } else { branch };
        place(ctx, c, Some(t), x + b / 2.0, rect.bottom() + V_GAP, depth + 1, br);
        x += b + H_GAP;
    }
}
