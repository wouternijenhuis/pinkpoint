//! The cursor artwork and its colours.

use crate::tint::{PINK, tint};

pub const SIZE: usize = 48;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Colour {
    Pink,
    Yellow,
    Blue,
}

impl Colour {
    pub const ALL: [Self; 3] = [Self::Pink, Self::Yellow, Self::Blue];

    pub fn name(self) -> &'static str {
        match self {
            Self::Pink => "Pink",
            Self::Yellow => "Yellow",
            Self::Blue => "Blue",
        }
    }

    pub fn rgb(self) -> [u8; 3] {
        match self {
            Self::Pink => PINK,
            Self::Yellow => [255, 205, 0],
            Self::Blue => [30, 140, 255],
        }
    }
}

/// One 48x48 cursor image. `hotspot` is the pixel that clicks.
pub struct Image {
    pub name: &'static str,
    pub hotspot: (i32, i32),
    /// Grey and alpha for each pixel, rows from top to bottom.
    grey_alpha: &'static [u8; SIZE * SIZE * 2],
}

macro_rules! images {
    ($($id:ident = $file:literal at $hotspot:expr;)*) => {
        $(pub static $id: Image = Image {
            name: $file,
            hotspot: $hotspot,
            grey_alpha: include_bytes!(concat!(env!("OUT_DIR"), "/", $file, ".bin")),
        };)*
        pub static ALL: &[&Image] = &[$(&$id),*];
    };
}

images! {
    POINT = "point" at (3, 3);
    ATTACK = "attack" at (3, 3);
    TARGET = "target" at (24, 24);
    LINK = "link" at (3, 3);
    TEXT = "text" at (24, 24);
    BUSY = "busy" at (24, 24);
    MOVE = "move" at (24, 24);
    UNAVAILABLE = "unavailable" at (24, 24);
    RESIZE_WE = "resize_we" at (24, 24);
    RESIZE_NWSE = "resize_nwse" at (24, 24);
    RESIZE_NS = "resize_ns" at (24, 24);
    RESIZE_NESW = "resize_nesw" at (24, 24);
}

impl Image {
    /// Pixels as `0xAARRGGBB`, which is what Windows bitmaps use.
    pub fn pixels(&self, colour: Colour) -> Vec<u32> {
        self.grey_alpha
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&[grey, alpha]| {
                let [r, g, b] = tint(grey, colour.rgb());
                u32::from_be_bytes([alpha, r, g, b])
            })
            .collect()
    }

    /// Like `pixels`, with the colours multiplied by alpha, as layered windows need.
    pub fn premultiplied_pixels(&self, colour: Colour) -> Vec<u32> {
        let mut pixels = self.pixels(colour);
        for pixel in &mut pixels {
            let [a, r, g, b] = pixel.to_be_bytes();
            let scale = |channel: u8| (u32::from(channel) * u32::from(a) / 255) as u8;
            *pixel = u32::from_be_bytes([a, scale(r), scale(g), scale(b)]);
        }
        pixels
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn alpha_at(image: &Image, x: i32, y: i32) -> u32 {
        image.pixels(Colour::Pink)[y as usize * SIZE + x as usize] >> 24
    }

    #[test]
    fn tint_keeps_black_and_white_and_colours_mid_grey() {
        for colour in Colour::ALL {
            assert_eq!(tint(0, colour.rgb()), [0, 0, 0]);
            assert_eq!(tint(128, colour.rgb()), colour.rgb());
            assert_eq!(tint(255, colour.rgb()), [255, 255, 255]);
        }
    }

    #[test]
    fn every_image_is_48_by_48() {
        for image in ALL {
            assert_eq!(image.pixels(Colour::Pink).len(), 48 * 48, "{}", image.name);
        }
    }

    #[test]
    fn every_hotspot_is_on_the_visible_cursor() {
        for image in ALL {
            let (x, y) = image.hotspot;
            assert!(alpha_at(image, x, y) > 200, "{}", image.name);
        }
    }

    #[test]
    fn artwork_is_not_cut_off_at_the_edges() {
        for image in ALL {
            for i in 0..SIZE as i32 {
                for (x, y) in [(i, 0), (i, 47), (0, i), (47, i)] {
                    assert!(alpha_at(image, x, y) < 128, "{} at {x},{y}", image.name);
                }
            }
        }
    }

    #[test]
    fn premultiplied_colours_never_exceed_alpha() {
        for pixel in POINT.premultiplied_pixels(Colour::Yellow) {
            let [a, r, g, b] = pixel.to_be_bytes();
            assert!(r <= a && g <= a && b <= a);
        }
    }
}
