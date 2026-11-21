//! Balanced mind map: main branches split between right and left so both
//! sides are about the same height. Right side gets the first branches
//! (top to bottom), left side the rest.

use super::horizontal::{band, h_gap, place_children, V_GAP};
use super::{Ctx, Rect, Side};
use crate::model::Topic;

pub fn layout(ctx: &mut Ctx, root: &Topic) {
    let (w, h) = ctx.size(root);
    let rect = Rect::new(-w / 2.0, -h / 2.0, w, h);
    ctx.push(root, None, rect, 0, 0, Side::Center);

    let kids: Vec<&Topic> = Ctx::visible_children(root).iter().collect();
    let bands: Vec<f32> = kids.iter().map(|c| band(ctx, c) + V_GAP).collect();
    let half: f32 = bands.iter().sum::<f32>() / 2.0;
    // Split where the right side's height is closest to half (at least one
    // branch on the right).
    let mut split = kids.len();
    let mut best = f32::MAX;
    let mut acc = 0.0;
    for (i, b) in bands.iter().enumerate() {
        acc += b;
        let diff = (acc - half).abs();
        if diff < best {
            best = diff;
            split = i + 1;
        }
    }

    // Branch colours follow child order regardless of side.
    let (right, left) = kids.split_at(split);
    place_side(ctx, root, right, 0, rect.right() + h_gap(0), 1.0);
    place_side(ctx, root, left, split, rect.x - h_gap(0), -1.0);
}

fn place_side(ctx: &mut Ctx, root: &Topic, kids: &[&Topic], first_branch: usize, anchor: f32, dir: f32) {
    // Place one by one so each keeps its global branch index.
    let total = super::horizontal::stack(ctx, kids);
    let mut y = -total / 2.0;
    for (i, c) in kids.iter().enumerate() {
        let b = band(ctx, c);
        place_children(ctx, root, std::slice::from_ref(c), anchor, y + b / 2.0, dir, 1, Some(first_branch + i));
        y += b + V_GAP;
    }
}
