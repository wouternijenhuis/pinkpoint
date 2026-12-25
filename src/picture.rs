//! Reads PNG and JPEG pictures with the decoder of Windows.

use pinkpoint::art::SIZE;
use std::sync::Arc;
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppBGR, IWICImagingFactory,
    WICBitmapDitherTypeNone, WICBitmapInterpolationModeFant, WICBitmapPaletteTypeCustom,
    WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
};
use windows::core::Result;

/// `SIZE` by `SIZE` pixels of `0x00RRGGBB`.
pub type Picture = Arc<Vec<u32>>;

/// Has to run once on each thread that uses `decode`.
pub fn start() {
    // SAFETY: only fails if the thread already chose another model, and then `decode` still works.
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
}

/// `None` if it is not a picture.
pub fn decode(file: &[u8]) -> Option<Picture> {
    read(file).ok().map(Arc::new)
}

fn read(file: &[u8]) -> Result<Vec<u32>> {
    let side = SIZE as u32;
    let mut bytes = vec![0; SIZE * SIZE * 4];
    // SAFETY: `file` outlives everything that reads from it, and `bytes` has room for every pixel.
    unsafe {
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let stream = factory.CreateStream()?;
        stream.InitializeFromMemory(file)?;
        let decoder = factory.CreateDecoderFromStream(
            &stream,
            std::ptr::null(),
            WICDecodeMetadataCacheOnDemand,
        )?;
        let scaler = factory.CreateBitmapScaler()?;
        scaler.Initialize(
            &decoder.GetFrame(0)?,
            side,
            side,
            WICBitmapInterpolationModeFant,
        )?;
        let pixels = factory.CreateFormatConverter()?;
        pixels.Initialize(
            &scaler,
            &GUID_WICPixelFormat32bppBGR,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeCustom,
        )?;
        pixels.CopyPixels(std::ptr::null(), side * 4, &mut bytes)?;
    }
    let pixels = bytes.as_chunks::<4>().0.iter();
    Ok(pixels
        .map(|pixel| u32::from_le_bytes(*pixel) & 0x00ff_ffff)
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A bitmap of one red pixel.
    #[test]
    fn decodes_pictures_and_nothing_else() {
        start();
        let mut file = b"BM".to_vec();
        for part in [58u32, 0, 54, 40, 1, 1, 0x0018_0001, 0, 4, 0, 0, 0, 0] {
            file.extend(part.to_le_bytes());
        }
        file.extend([0, 0, 255, 0]);
        let picture = decode(&file).unwrap();
        assert_eq!(picture.len(), SIZE * SIZE);
        assert!(picture.iter().all(|&pixel| pixel == 0x00ff_0000));
        assert_eq!(decode(b"not a picture"), None);
        assert_eq!(decode(b""), None);
    }
}
