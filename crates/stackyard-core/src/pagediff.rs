//! Compares two pictures of a page (local and live, for Look before push):
//! how much of it changed, and a copy of the new one with the changed parts
//! marked.

use image::{imageops::FilterType, ImageFormat, Rgb, RgbImage};

use crate::{Error, Result};

/// Side of the squares compared; small changes such as anti-aliasing inside
/// one square don't count.
const BLOCK: u32 = 16;
/// A square counts as changed when its pixels differ by more than this on
/// average (0 to 255 per colour).
const THRESHOLD: f32 = 12.0;

pub struct Compared {
    /// Share of the page's squares that changed, 0 to 1.
    pub changed: f32,
    /// `after` as a JPEG with the changed squares tinted red.
    pub marked: Vec<u8>,
    /// Both pictures as smaller JPEGs, to show side by side.
    pub before: Vec<u8>,
    pub after: Vec<u8>,
}

fn decode(bytes: &[u8]) -> Result<RgbImage> {
    image::load_from_memory(bytes)
        .map(|i| i.to_rgb8())
        .map_err(|e| Error::Shell(format!("the picture could not be read: {e}")))
}

fn jpeg(img: &RgbImage, width: u32) -> Result<Vec<u8>> {
    let img = if img.width() > width {
        let height = (img.height() as u64 * width as u64 / img.width() as u64).max(1) as u32;
        image::imageops::resize(img, width, height, FilterType::Triangle)
    } else {
        img.clone()
    };
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, ImageFormat::Jpeg)
        .map_err(|e| Error::Shell(format!("the picture could not be saved: {e}")))?;
    Ok(out.into_inner())
}

/// Compares `before` with `after` (PNG or JPEG bytes); a different size
/// is scaled to `after`'s first. Pictures come back `width` wide at most.
pub fn compare(before: &[u8], after: &[u8], width: u32) -> Result<Compared> {
    let mut a = decode(before)?;
    let b = decode(after)?;
    if a.dimensions() != b.dimensions() {
        a = image::imageops::resize(&a, b.width(), b.height(), FilterType::Triangle);
    }
    let (w, h) = b.dimensions();
    let mut marked = b.clone();
    let (mut total, mut changed) = (0u32, 0u32);
    for by in (0..h).step_by(BLOCK as usize) {
        for bx in (0..w).step_by(BLOCK as usize) {
            let (x1, y1) = ((bx + BLOCK).min(w), (by + BLOCK).min(h));
            let mut sum = 0u64;
            for y in by..y1 {
                for x in bx..x1 {
                    let (p, q) = (a.get_pixel(x, y).0, b.get_pixel(x, y).0);
                    sum += (0..3).map(|i| p[i].abs_diff(q[i]) as u64).sum::<u64>();
                }
            }
            let pixels = ((x1 - bx) * (y1 - by) * 3) as f32;
            total += 1;
            if sum as f32 / pixels > THRESHOLD {
                changed += 1;
                for y in by..y1 {
                    for x in bx..x1 {
                        let px = marked.get_pixel_mut(x, y);
                        let edge = x == bx || y == by || x + 1 == x1 || y + 1 == y1;
                        *px = if edge {
                            Rgb([230, 40, 40])
                        } else {
                            Rgb([
                                ((px.0[0] as u16 + 255) / 2) as u8,
                                (px.0[1] as u16 * 2 / 3) as u8,
                                (px.0[2] as u16 * 2 / 3) as u8,
                            ])
                        };
                    }
                }
            }
        }
    }
    Ok(Compared {
        changed: if total == 0 {
            0.0
        } else {
            changed as f32 / total as f32
        },
        marked: jpeg(&marked, width)?,
        before: jpeg(&a, width)?,
        after: jpeg(&b, width)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(img: &RgbImage) -> Vec<u8> {
        let mut out = std::io::Cursor::new(Vec::new());
        img.write_to(&mut out, ImageFormat::Png).unwrap();
        out.into_inner()
    }

    #[test]
    fn the_same_page_has_no_changes() {
        let img = RgbImage::from_pixel(64, 64, Rgb([250, 250, 250]));
        let c = compare(&png(&img), &png(&img), 800).unwrap();
        assert_eq!(c.changed, 0.0);
        assert!(!c.marked.is_empty());
    }

    #[test]
    fn a_changed_corner_is_found() {
        let a = RgbImage::from_pixel(64, 64, Rgb([250, 250, 250]));
        let mut b = a.clone();
        for y in 0..16 {
            for x in 0..16 {
                b.put_pixel(x, y, Rgb([0, 0, 0]));
            }
        }
        let c = compare(&png(&a), &png(&b), 800).unwrap();
        assert!((c.changed - 1.0 / 16.0).abs() < 1e-6, "{}", c.changed);
    }

    #[test]
    fn a_different_size_is_scaled() {
        let a = RgbImage::from_pixel(32, 32, Rgb([10, 10, 10]));
        let b = RgbImage::from_pixel(64, 64, Rgb([10, 10, 10]));
        assert_eq!(compare(&png(&a), &png(&b), 800).unwrap().changed, 0.0);
    }
}
