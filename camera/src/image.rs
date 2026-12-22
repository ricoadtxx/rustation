//! Decoded photo.

use std::fmt;

use zune_core::bytestream::ZCursor;
use zune_core::colorspace::ColorSpace;
use zune_core::options::DecoderOptions;
use zune_jpeg::JpegDecoder;

use crate::CameraError;

/// Largest accepted photo side, pixels (bounds the allocation of a hostile file).
const MAX_SIDE: usize = 16_384;

/// An 8-bit RGB image, row-major from the top left.
#[derive(Clone, PartialEq, Eq)]
pub struct Image {
    width: u32,
    height: u32,
    rgb: Vec<u8>,
}

impl fmt::Debug for Image {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Image({}x{})", self.width, self.height)
    }
}

impl Image {
    /// Decode a JPEG held in memory.
    pub fn from_jpeg(data: &[u8]) -> Result<Image, CameraError> {
        let options = DecoderOptions::default()
            .set_max_width(MAX_SIDE)
            .set_max_height(MAX_SIDE)
            .set_strict_mode(true)
            .jpeg_set_out_colorspace(ColorSpace::RGB);
        let mut decoder = JpegDecoder::new_with_options(ZCursor::new(data), options);
        let rgb = decoder.decode().map_err(|_| CameraError::Jpeg)?;
        let info = decoder.info().ok_or(CameraError::Jpeg)?;
        let (width, height) = (u32::from(info.width), u32::from(info.height));
        if rgb.len() != width as usize * height as usize * 3 {
            return Err(CameraError::Jpeg);
        }
        Ok(Image { width, height, rgb })
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    /// Row-major RGB bytes.
    pub fn rgb(&self) -> &[u8] {
        &self.rgb
    }

    /// Nearest pixel: pixel `i` covers `[i, i + 1)`. `None` outside the image.
    pub fn sample(&self, u: f64, v: f64) -> Option<[u8; 3]> {
        // the comparisons are false for NaN
        if !(u >= 0.0 && v >= 0.0 && u < f64::from(self.width) && v < f64::from(self.height)) {
            return None;
        }
        let i = (v as usize * self.width as usize + u as usize) * 3;
        match self.rgb.get(i..i + 3)? {
            &[r, g, b] => Some([r, g, b]),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sample_is_nearest_pixel_and_bounded() {
        let img = Image {
            width: 2,
            height: 1,
            rgb: vec![1, 2, 3, 4, 5, 6],
        };
        assert_eq!(img.sample(0.99, 0.5), Some([1, 2, 3]));
        assert_eq!(img.sample(1.0, 0.0), Some([4, 5, 6]));
        for (u, v) in [(2.0, 0.0), (0.0, 1.0), (-0.1, 0.0), (f64::NAN, 0.0)] {
            assert_eq!(img.sample(u, v), None);
        }
    }

    #[test]
    fn garbage_is_a_typed_error() {
        assert_eq!(Image::from_jpeg(&[]), Err(CameraError::Jpeg));
        assert_eq!(
            Image::from_jpeg(&[0xFF, 0xD8, 0, 1, 2]),
            Err(CameraError::Jpeg)
        );
    }
}
