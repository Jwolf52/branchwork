//! Renders `assets/icon.svg` into the files the app uses:
//! - `assets/icon.ico`      Windows exe icon (16–256 px)
//! - `assets/icon-128.rgba` raw RGBA pixels for the window/taskbar icon
//! - `assets/icon-256.png`  for Linux desktop files
//!
//! Run after changing the SVG: `cargo run -p bw-core --example make_icon`

use std::path::PathBuf;

use resvg::{tiny_skia, usvg};

fn render(tree: &usvg::Tree, px: u32) -> tiny_skia::Pixmap {
    let mut pm = tiny_skia::Pixmap::new(px, px).unwrap();
    let s = px as f32 / tree.size().width();
    resvg::render(tree, tiny_skia::Transform::from_scale(s, s), &mut pm.as_mut());
    pm
}

/// Straight (not premultiplied) RGBA rows, top to bottom.
fn rgba(pm: &tiny_skia::Pixmap) -> Vec<u8> {
    pm.pixels()
        .iter()
        .flat_map(|p| {
            let c = p.demultiply();
            [c.red(), c.green(), c.blue(), c.alpha()]
        })
        .collect()
}

/// A 32-bit DIB icon image: header, BGRA rows bottom-up, then the AND mask.
fn dib(pm: &tiny_skia::Pixmap) -> Vec<u8> {
    let (w, h) = (pm.width(), pm.height());
    let px = rgba(pm);
    let mut out = Vec::new();
    for v in [40u32, w, h * 2] {
        out.extend(v.to_le_bytes());
    }
    out.extend(1u16.to_le_bytes()); // planes
    out.extend(32u16.to_le_bytes()); // bits per pixel
    for _ in 0..6 {
        out.extend(0u32.to_le_bytes()); // compression, size, resolution, colours
    }
    for y in (0..h).rev() {
        for x in 0..w {
            let i = ((y * w + x) * 4) as usize;
            out.extend([px[i + 2], px[i + 1], px[i], px[i + 3]]);
        }
    }
    let mask_row = (w.div_ceil(32) * 4) as usize;
    out.extend(std::iter::repeat_n(0u8, mask_row * h as usize));
    out
}

fn main() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");
    let svg = std::fs::read_to_string(root.join("icon.svg")).expect("read icon.svg");
    let tree = usvg::Tree::from_str(&svg, &usvg::Options::default()).expect("parse icon.svg");

    // .ico: small sizes as DIBs, 256 as PNG (what Windows expects).
    let sizes = [16u32, 20, 24, 32, 40, 48, 64, 128, 256];
    let images: Vec<Vec<u8>> = sizes
        .iter()
        .map(|&s| {
            let pm = render(&tree, s);
            if s >= 256 {
                pm.encode_png().unwrap()
            } else {
                dib(&pm)
            }
        })
        .collect();
    let mut ico = Vec::new();
    ico.extend(0u16.to_le_bytes());
    ico.extend(1u16.to_le_bytes()); // type: icon
    ico.extend((sizes.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * sizes.len() as u32;
    for (s, img) in sizes.iter().zip(&images) {
        let b = if *s >= 256 { 0 } else { *s as u8 };
        ico.extend([b, b, 0, 0]);
        ico.extend(1u16.to_le_bytes());
        ico.extend(32u16.to_le_bytes());
        ico.extend((img.len() as u32).to_le_bytes());
        ico.extend(offset.to_le_bytes());
        offset += img.len() as u32;
    }
    for img in &images {
        ico.extend(img);
    }
    std::fs::write(root.join("icon.ico"), ico).unwrap();
    std::fs::write(root.join("icon-128.rgba"), rgba(&render(&tree, 128))).unwrap();
    std::fs::write(root.join("icon-256.png"), render(&tree, 256).encode_png().unwrap()).unwrap();
    println!("wrote icon.ico, icon-128.rgba, icon-256.png to {}", root.display());
}
