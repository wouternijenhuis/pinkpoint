//! The cursor artwork and its colours.

use crate::tint::{PINK, tint};

pub const SIZE: usize = 64;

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

    /// The opposite hue, just as bright: green for pink, blue for yellow, orange for blue.
    pub fn inverted_rgb(self) -> [u8; 3] {
        let [r, g, b] = self.rgb();
        let sum = r.max(g).max(b) as u16 + r.min(g).min(b) as u16;
        [r, g, b].map(|channel| (sum - channel as u16) as u8)
    }
}

/// One 64x64 cursor image. `hotspot` is the pixel that clicks.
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
    POINT = "point" at (4, 4);
    ATTACK = "attack" at (4, 4);
    TARGET = "target" at (32, 32);
    LINK = "link" at (4, 4);
    TEXT = "text" at (32, 32);
    BUSY = "busy" at (32, 32);
    MOVE = "move" at (32, 32);
    UNAVAILABLE = "unavailable" at (32, 32);
    RESIZE_WE = "resize_we" at (32, 32);
    RESIZE_NWSE = "resize_nwse" at (32, 32);
    RESIZE_NS = "resize_ns" at (32, 32);
    RESIZE_NESW = "resize_nesw" at (32, 32);
}

impl Image {
    /// Pixels as `0xAARRGGBB`, which is what Windows bitmaps use.
    pub fn pixels(&self, colour: Colour) -> Vec<u32> {
        self.tinted(colour.rgb())
    }

    fn tinted(&self, colour: [u8; 3]) -> Vec<u32> {
        self.grey_alpha
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&[grey, alpha]| {
                let [r, g, b] = tint(grey, colour);
                u32::from_be_bytes([alpha, r, g, b])
            })
            .collect()
    }

    /// Like `pixels`, with the colours multiplied by alpha, as layered windows need.
    pub fn premultiplied_pixels(&self, colour: [u8; 3]) -> Vec<u32> {
        let mut pixels = self.tinted(colour);
        for pixel in &mut pixels {
            let [a, r, g, b] = pixel.to_be_bytes();
            let scale = |channel: u8| (u32::from(channel) * u32::from(a) / 255) as u8;
            *pixel = u32::from_be_bytes([a, scale(r), scale(g), scale(b)]);
        }
        pixels
    }
}

/// What a cursor that the game set looks like.
#[derive(Default)]
pub struct GameCursor {
    /// Our picture for it, or `None` for the game's normal cursor.
    pub image: Option<&'static Image>,
    /// League turns its cursors red while it targets champions only. Ours get the inverted colour.
    pub red: bool,
}

impl GameCursor {
    /// Goes by looks, because the handle differs every time the game starts. Pixels are
    /// `0xAARRGGBB`.
    pub fn recognise(hotspot: (u32, u32), width: u32, pixels: &[u32]) -> Self {
        let (mut visible, mut bright, mut red, mut badge) = (0, 0, 0, 0);
        let (mut left, mut right, mut top, mut bottom) = (u32::MAX, 0, u32::MAX, 0);
        for (index, pixel) in (0..).zip(pixels) {
            let [_, r, g, b] = pixel.to_be_bytes().map(u32::from);
            let brightness = r.max(g).max(b);
            if brightness >= 24 {
                let (x, y) = (index % width, index / width);
                (left, right) = (left.min(x), right.max(x));
                (top, bottom) = (top.min(y), bottom.max(y));
                visible += 1;
                badge += u32::from(x * 3 > width * 2 && y * 2 < width);
            }
            if brightness >= 100 {
                bright += 1;
                red += u32::from(r > 2 * g && r > 2 * b);
            }
        }
        let red = red * 20 > bright;
        // A sword is thin and leaves most of its box empty. An arrow fills more than half.
        let thin = visible > 0 && visible * 2 < (right - left + 1) * (bottom - top + 1);
        let middle = width / 3..=width * 2 / 3;
        let image = if middle.contains(&hotspot.0) && middle.contains(&hotspot.1) {
            Some(&TARGET)
        } else if thin && !red && badge * 10 > visible {
            // The sword has a small "no" sign at the top right when it cannot attack. A red mark
            // there means champions only.
            Some(&UNAVAILABLE)
        } else if thin {
            Some(&ATTACK)
        } else {
            None
        };
        Self { image, red }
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
    fn game_cursors_are_recognised() {
        const GOLD: u32 = 0xff_c8_a0_50;
        const RED: u32 = 0xff_d0_20_18;
        let draw = |colour_at: &dyn Fn(u32, u32) -> u32| -> Vec<u32> {
            (0..48 * 48).map(|i| colour_at(i % 48, i / 48)).collect()
        };
        let recognise = |hotspot, pixels: &[u32]| {
            let cursor = GameCursor::recognise(hotspot, 48, pixels);
            (cursor.image.map(|image| image.name), cursor.red)
        };
        let is_gem = |x, y| (5..12).contains(&x) && (15..25).contains(&y);
        let arrow = |gem| {
            draw(&|x, y| match x < 25 && y < 38 && x <= y {
                true if is_gem(x, y) => gem,
                true => GOLD,
                false => 0,
            })
        };
        let sword = |blade| {
            draw(&|x, y| {
                if x < 40 && x.abs_diff(y) < 5 {
                    blade
                } else {
                    0
                }
            })
        };
        assert_eq!(recognise((3, 3), &arrow(GOLD)), (None, false));
        assert_eq!(recognise((3, 3), &arrow(RED)), (None, true));
        assert_eq!(recognise((3, 3), &sword(GOLD)), (Some("attack"), false));
        assert_eq!(recognise((3, 3), &sword(RED)), (Some("attack"), true));
        let marked_sword = |mark| {
            let mut pixels = sword(GOLD);
            for y in 5..17 {
                pixels[y * 48 + 34..y * 48 + 46].fill(mark);
            }
            pixels
        };
        assert_eq!(
            recognise((3, 3), &marked_sword(RED)),
            (Some("attack"), true)
        );
        assert_eq!(
            recognise((3, 3), &marked_sword(GOLD)),
            (Some("unavailable"), false)
        );
        assert_eq!(recognise((24, 24), &arrow(GOLD)), (Some("target"), false));
        assert_eq!(recognise((0, 0), &[]), (None, false));
    }

    #[test]
    fn every_image_is_64_by_64() {
        for image in ALL {
            assert_eq!(image.pixels(Colour::Pink).len(), 64 * 64, "{}", image.name);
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
                for (x, y) in [(i, 0), (i, SIZE as i32 - 1), (0, i), (SIZE as i32 - 1, i)] {
                    assert!(alpha_at(image, x, y) < 128, "{} at {x},{y}", image.name);
                }
            }
        }
    }

    #[test]
    fn premultiplied_colours_never_exceed_alpha() {
        for pixel in POINT.premultiplied_pixels(Colour::Yellow.rgb()) {
            let [a, r, g, b] = pixel.to_be_bytes();
            assert!(r <= a && g <= a && b <= a);
        }
    }
}
