//! Draws the README picture: `cargo run --example contact_sheet docs/in-game.png`
//!
//! One row per colour. Left: the cursors in a game. Right: the same while targeting champions only.

use pinkpoint::art::{ATTACK, Colour, Image, POINT, SIZE, TARGET, UNAVAILABLE};
use resvg::tiny_skia::{Color, Pixmap, PixmapPaint, PremultipliedColorU8, Transform};

const IMAGES: [&Image; 4] = [&POINT, &ATTACK, &TARGET, &UNAVAILABLE];
const CELL: usize = SIZE + 24;
const GAP: usize = 40;
const SCALE: usize = 2;

fn main() {
    let path = std::env::args().nth(1).expect("output path");
    let width = (2 * IMAGES.len() * CELL + GAP) * SCALE;
    let height = Colour::ALL.len() * CELL * SCALE;
    let mut sheet = Pixmap::new(width as u32, height as u32).unwrap();
    sheet.fill(Color::from_rgba8(74, 105, 52, 255));
    for (row, colour) in Colour::ALL.into_iter().enumerate() {
        for (half, rgb) in [colour.rgb(), colour.inverted_rgb()]
            .into_iter()
            .enumerate()
        {
            for (column, image) in IMAGES.into_iter().enumerate() {
                let mut cursor = Pixmap::new(SIZE as u32, SIZE as u32).unwrap();
                let pixels = image.premultiplied_pixels(rgb);
                for (to, from) in cursor.pixels_mut().iter_mut().zip(pixels) {
                    let [a, r, g, b] = from.to_be_bytes();
                    *to = PremultipliedColorU8::from_rgba(r, g, b, a).unwrap();
                }
                let x = half * (IMAGES.len() * CELL + GAP) + column * CELL + 12;
                let y = row * CELL + 12;
                sheet.draw_pixmap(
                    x as i32,
                    y as i32,
                    cursor.as_ref(),
                    &PixmapPaint::default(),
                    Transform::from_scale(SCALE as f32, SCALE as f32),
                    None,
                );
            }
        }
    }
    sheet.save_png(path).unwrap();
}
