//! Rasterises the SVG artwork, so the app itself ships only raw pixels.

use resvg::{tiny_skia, usvg};
use std::{env, fs, path::PathBuf};

#[path = "src/tint.rs"]
mod tint;

const SIZE: u32 = 64;

/// Name, source file and clockwise rotation.
const IMAGES: [(&str, &str, f32); 12] = [
    ("point", "point", 0.0),
    ("attack", "attack", 0.0),
    ("target", "target", 0.0),
    ("link", "link", 0.0),
    ("text", "text", 0.0),
    ("busy", "busy", 0.0),
    ("move", "move", 0.0),
    ("unavailable", "unavailable", 0.0),
    ("resize_we", "resize", 0.0),
    ("resize_nwse", "resize", 45.0),
    ("resize_ns", "resize", 90.0),
    ("resize_nesw", "resize", 135.0),
];

/// Drawn in one colour in the in-game panels, so only their alpha is kept.
const ICONS: [&str; 5] = ["minion", "fight", "gold", "dragon", "baron"];

fn render(file: &str, size: u32, degrees: f32) -> tiny_skia::Pixmap {
    let svg = fs::read(format!("assets/{file}.svg")).unwrap();
    let tree = usvg::Tree::from_data(&svg, &usvg::Options::default(), &usvg::Resolvers::default())
        .unwrap();
    let mut pixmap = tiny_skia::Pixmap::new(size, size).unwrap();
    let scale = size as f32 / tree.size().width();
    let centre = size as f32 / 2.0;
    let transform = tiny_skia::Transform::from_scale(scale, scale).post_concat(
        tiny_skia::Transform::from_rotate_at(degrees, centre, centre),
    );
    resvg::render(&tree, transform, &mut pixmap.as_mut());
    pixmap
}

/// An `.ico` file is a small directory followed by one PNG per size.
fn icon() -> Vec<u8> {
    let sizes = [16u32, 20, 24, 32, 48, 256];
    let pngs = sizes.map(|size| {
        let mut pixmap = render("point", size, 0.0);
        for pixel in pixmap.pixels_mut() {
            let straight = pixel.demultiply();
            let [r, g, b] = tint::tint(straight.red(), tint::PINK);
            *pixel = tiny_skia::ColorU8::from_rgba(r, g, b, straight.alpha()).premultiply();
        }
        pixmap.encode_png().unwrap()
    });

    let mut file = Vec::new();
    for value in [0u16, 1, sizes.len() as u16] {
        file.extend(value.to_le_bytes());
    }
    let mut offset = 6 + 16 * sizes.len() as u32;
    for (size, png) in sizes.iter().zip(&pngs) {
        // 256 is stored as 0.
        file.extend([*size as u8, *size as u8, 0, 0, 1, 0, 32, 0]);
        file.extend((png.len() as u32).to_le_bytes());
        file.extend(offset.to_le_bytes());
        offset += png.len() as u32;
    }
    file.extend(pngs.concat());
    file
}

fn main() {
    println!("cargo:rerun-if-changed=assets");
    println!("cargo:rerun-if-changed=src/tint.rs");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=app.manifest");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());

    // Two bytes per pixel, grey and alpha, not premultiplied.
    for (name, file, degrees) in IMAGES {
        let pixels: Vec<u8> = render(file, SIZE, degrees)
            .pixels()
            .iter()
            .flat_map(|pixel| {
                let straight = pixel.demultiply();
                [straight.red(), straight.alpha()]
            })
            .collect();
        fs::write(out.join(format!("{name}.bin")), pixels).unwrap();
    }

    for name in ICONS {
        let alpha: Vec<u8> = render(&format!("icons/{name}"), SIZE, 0.0)
            .pixels()
            .iter()
            .map(|pixel| pixel.alpha())
            .collect();
        fs::write(out.join(format!("icon_{name}.bin")), alpha).unwrap();
    }

    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let icon_path = out.join("pinkpoint.ico");
        fs::write(&icon_path, icon()).unwrap();
        winresource::WindowsResource::new()
            .set_icon(icon_path.to_str().unwrap())
            .set_manifest_file("app.manifest")
            .compile()
            .unwrap();
    }
}
