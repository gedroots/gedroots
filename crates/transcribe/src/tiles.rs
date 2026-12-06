//! Cutting a tall page into strips.
//!
//! The model sees an image at most [`MODEL_EDGE`] pixels on its longest side: a
//! whole page is shrunk until small print and handwriting become unreadable, and
//! every model of the benchmark then invents names. A tall image is therefore cut
//! into horizontal strips no taller than that edge (or than the image is wide),
//! each cut made on the emptiest row, between two lines of text.

use image::{GrayImage, Luma};

/// Longest side of the images LightOnOCR is trained on.
pub const MODEL_EDGE: u32 = 1540;

/// Strips no taller than this many times their width (or [`MODEL_EDGE`]).
const MAX_RATIO: f32 = 1.3;

/// Rows of `image` where each strip starts and ends: `[0, …, height]`.
pub fn strips(image: &GrayImage) -> Vec<u32> {
    let (width, height) = image.dimensions();
    let target = width.max(MODEL_EDGE.min(height));
    if (height as f32) <= target as f32 * MAX_RATIO {
        return vec![0, height];
    }
    let ink = row_ink(image);
    let mut cuts = vec![0];
    let mut start = 0;
    while height - start > (target as f32 * MAX_RATIO) as u32 {
        // Look for the emptiest row in the last fifth of the ideal strip.
        let from = start + target * 4 / 5;
        let to = (start + target).min(height - 1);
        let cut = (from..=to).min_by_key(|&row| (ink[row as usize], to - row)).unwrap_or(to);
        cuts.push(cut);
        start = cut;
    }
    cuts.push(height);
    cuts
}

/// Ink on each row: the number of pixels clearly darker than the paper.
fn row_ink(image: &GrayImage) -> Vec<u32> {
    let paper = paper_level(image);
    let threshold = paper.saturating_sub(60);
    image.rows().map(|row| row.filter(|Luma([v])| *v < threshold).count() as u32).collect()
}

/// Typical brightness of the paper: the median of the image (most of a record
/// page is paper, yellowed or grey on a scan).
fn paper_level(image: &GrayImage) -> u8 {
    let mut histogram = [0u64; 256];
    for Luma([v]) in image.pixels() {
        histogram[*v as usize] += 1;
    }
    let half = (image.width() as u64 * image.height() as u64) / 2;
    let mut seen = 0;
    for (level, count) in histogram.iter().enumerate() {
        seen += count;
        if seen > half {
            return level as u8;
        }
    }
    255
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A page of `lines` black text lines on light paper, `pitch` pixels apart.
    fn page(width: u32, height: u32, pitch: u32) -> GrayImage {
        GrayImage::from_fn(width, height, |x, y| {
            let in_line = y % pitch < pitch / 2;
            if in_line && x % 7 < 3 { Luma([20]) } else { Luma([225]) }
        })
    }

    #[test]
    fn small_images_are_not_cut() {
        assert_eq!(strips(&page(1200, 900, 40)), [0, 900]);
        assert_eq!(strips(&page(800, 1500, 40)), [0, 1500]);
    }

    #[test]
    fn tall_pages_are_cut_between_lines() {
        let image = page(1000, 4200, 40);
        let cuts = strips(&image);
        assert_eq!(*cuts.first().unwrap(), 0);
        assert_eq!(*cuts.last().unwrap(), 4200);
        assert!(cuts.len() >= 3, "{cuts:?}");
        for pair in cuts.windows(2) {
            let height = pair[1] - pair[0];
            assert!(height <= (1540.0 * MAX_RATIO) as u32, "{cuts:?}");
        }
        // Every inner cut falls in the gap between two lines, never through one.
        for &cut in &cuts[1..cuts.len() - 1] {
            assert!(cut % 40 >= 20, "cut {cut} goes through a line");
        }
    }
}
