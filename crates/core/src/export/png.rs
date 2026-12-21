use std::sync::OnceLock;

use resvg::{tiny_skia, usvg};

use crate::model::Sheet;

fn fonts() -> std::sync::Arc<usvg::fontdb::Database> {
    static DB: OnceLock<std::sync::Arc<usvg::fontdb::Database>> = OnceLock::new();
    DB.get_or_init(|| {
        let mut db = usvg::fontdb::Database::new();
        db.load_system_fonts();
        std::sync::Arc::new(db)
    })
    .clone()
}

/// Renders an SVG string to PNG bytes at `scale` (2.0 = sharp on high-DPI).
pub fn svg_to_png(svg: &str, scale: f32) -> Result<Vec<u8>, String> {
    let opt = usvg::Options { fontdb: fonts(), ..Default::default() };
    let tree = usvg::Tree::from_str(svg, &opt).map_err(|e| e.to_string())?;
    let size = tree.size();
    let w = (size.width() * scale).ceil().max(1.0) as u32;
    let h = (size.height() * scale).ceil().max(1.0) as u32;
    let mut pixmap = tiny_skia::Pixmap::new(w, h).ok_or("map is too large to render")?;
    resvg::render(&tree, tiny_skia::Transform::from_scale(scale, scale), &mut pixmap.as_mut());
    pixmap.encode_png().map_err(|e| e.to_string())
}

pub fn export_png(sheet: &Sheet, scale: f32) -> Result<Vec<u8>, String> {
    svg_to_png(&super::svg::export_svg(sheet), scale)
}

fn render_icon_pixmap(svg: &str, px: u32) -> Result<tiny_skia::Pixmap, String> {
    let tree = usvg::Tree::from_str(svg, &usvg::Options::default()).map_err(|e| e.to_string())?;
    let mut pm = tiny_skia::Pixmap::new(px, px).ok_or("invalid icon size")?;
    let s = px as f32 / tree.size().width().max(1.0);
    resvg::render(&tree, tiny_skia::Transform::from_scale(s, s), &mut pm.as_mut());
    Ok(pm)
}

/// Renders a square geometric icon SVG to PNG bytes at `px × px` (no system font scan).
pub fn icon_svg_to_png(svg: &str, px: u32) -> Result<Vec<u8>, String> {
    render_icon_pixmap(svg, px)?.encode_png().map_err(|e| e.to_string())
}

/// Renders a square geometric icon SVG to straight (non-premultiplied) RGBA bytes at `px × px`.
pub fn icon_svg_to_rgba(svg: &str, px: u32) -> Result<Vec<u8>, String> {
    let pm = render_icon_pixmap(svg, px)?;
    Ok(pm
        .pixels()
        .iter()
        .flat_map(|p| {
            let c = p.demultiply();
            [c.red(), c.green(), c.blue(), c.alpha()]
        })
        .collect())
}
