//! Turns grey artwork into coloured artwork. Also compiled into `build.rs` for the app icon.

/// Maps grey to colour: black stays black, mid grey becomes `colour`, white stays white.
pub fn tint(grey: u8, colour: [u8; 3]) -> [u8; 3] {
    let grey = u32::from(grey);
    colour.map(|channel| {
        let channel = u32::from(channel);
        let value = if grey < 128 {
            channel * grey / 128
        } else {
            channel + (255 - channel) * (grey - 128) / 127
        };
        value as u8
    })
}

pub const PINK: [u8; 3] = [255, 100, 190];
