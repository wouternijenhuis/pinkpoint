//! Draws every cursor in every colour: `cargo run --example contact_sheet docs/cursors.png`

use pinkpoint::art::{ALL, Colour, SIZE};
use resvg::tiny_skia::{ColorU8, Pixmap};

const CELL: usize = 60;
const SCALE: usize = 2;
const BACKGROUNDS: [[u8; 3]; 3] = [[245, 245, 245], [28, 30, 38], [74, 105, 52]];

fn main() {
    let path = std::env::args().nth(1).expect("output path");
    let (width, height) = (CELL * ALL.len(), CELL * 9);
    let mut sheet = Pixmap::new((width * SCALE) as u32, (height * SCALE) as u32).unwrap();
    for y in 0..height * SCALE {
        for x in 0..width * SCALE {
            let (px, py) = (x / SCALE, y / SCALE);
            let row = py / CELL;
            let mut rgb = BACKGROUNDS[row / 3];
            let (ix, iy) = ((px % CELL).wrapping_sub(6), (py % CELL).wrapping_sub(6));
            if ix < SIZE && iy < SIZE {
                let pixel = ALL[px / CELL].pixels(Colour::ALL[row % 3])[iy * SIZE + ix];
                let [a, r, g, b] = pixel.to_be_bytes().map(u32::from);
                for (under, over) in rgb.iter_mut().zip([r, g, b]) {
                    *under = ((over * a + u32::from(*under) * (255 - a)) / 255) as u8;
                }
            }
            sheet.pixels_mut()[y * width * SCALE + x] =
                ColorU8::from_rgba(rgb[0], rgb[1], rgb[2], 255).premultiply();
        }
    }
    sheet.save_png(path).unwrap();
}
