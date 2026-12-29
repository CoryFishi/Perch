//! Album art from the media session. Corners are cut here because the software
//! renderer draws images square.
use image::{RgbaImage, imageops::FilterType};
use std::io::Cursor;

/// Two sizes, so the bar does not shrink the full cover on every frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Art {
    pub small: Picture,
    pub large: Picture,
}

/// Square RGBA pixels.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picture {
    pub side: u32,
    pub rgba: Vec<u8>,
}

impl Art {
    pub(super) fn decode(bytes: &[u8]) -> Option<Self> {
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(4096);
        limits.max_image_height = Some(4096);
        limits.max_alloc = Some(64 * 1024 * 1024);
        let mut reader = image::ImageReader::new(Cursor::new(bytes))
            .with_guessed_format()
            .ok()?;
        reader.limits(limits);
        Some(Self::new(&reader.decode().ok()?))
    }

    pub fn new(image: &image::DynamicImage) -> Self {
        let large = image.resize_to_fill(256, 256, FilterType::Triangle);
        let small = large.resize_exact(58, 58, FilterType::Triangle);
        Self {
            small: rounded(small.to_rgba8(), 14.),
            large: rounded(large.to_rgba8(), 24.),
        }
    }
}

fn rounded(mut image: RgbaImage, radius: f32) -> Picture {
    let side = image.width();
    let edge = side as f32;
    for (x, y, pixel) in image.enumerate_pixels_mut() {
        let past = |v: u32| {
            let v = v as f32 + 0.5;
            (radius - v).max(v - (edge - radius)).max(0.)
        };
        let cover = (radius + 0.5 - past(x).hypot(past(y))).clamp(0., 1.);
        pixel[3] = (f32::from(pixel[3]) * cover).round() as u8;
    }
    Picture {
        side,
        rgba: image.into_raw(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn covers_are_square_with_clear_corners_and_bad_data_is_ignored() {
        let mut png = Cursor::new(Vec::new());
        RgbaImage::from_pixel(320, 180, image::Rgba([200, 80, 40, 255]))
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        let art = Art::decode(png.get_ref()).unwrap();
        for picture in [&art.small, &art.large] {
            let side = picture.side as usize;
            assert_eq!(picture.rgba.len(), side * side * 4);
            let alpha = |x: usize, y: usize| picture.rgba[(y * side + x) * 4 + 3];
            assert_eq!(alpha(0, 0), 0);
            assert_eq!(alpha(side - 1, side - 1), 0);
            assert_eq!(alpha(side / 2, 0), 255);
            assert_eq!(alpha(side / 2, side / 2), 255);
        }
        assert!(Art::decode(b"").is_none());
        assert!(Art::decode(&png.get_ref()[..60]).is_none());
    }
}
