//! Image exports. All three draw the same [`Scene`](crate::scene::Scene).

pub mod pdf;
pub mod png;
pub mod svg;

use crate::layout::{layout_sheet, ApproxMeasure};
use crate::model::Sheet;
use crate::scene::{self, Scene};

/// Lays out a sheet for export with the font-independent measure.
pub fn scene_for(sheet: &Sheet) -> Scene {
    let layout = layout_sheet(sheet, &ApproxMeasure);
    scene::build(sheet, &layout)
}

pub const FONT_FAMILY: &str = "'Segoe UI', 'Noto Sans', 'DejaVu Sans', Arial, sans-serif";
