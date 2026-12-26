// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Orange Pi Zero 2W's triangle copied by the CPU into a framebuffer of
//! the screen's size (tools/probes/orangepi_zero2w/opi_gpu_tri_hdmi with
//! `CONFIG_OPI_TRI_HDMI_COPY`): every pixel of the GPU's target a square of
//! [`scale`] pixels, in the middle, on one colour. Nothing is turned: the
//! target's first line is the copy's top line, as it is when the display
//! engine reads the target itself.

use super::orangepi_zero2w_frame::{HEIGHT, ROW_STRIDE, WIDTH};

/// The target's bytes: R, G, B, A in lines [`ROW_STRIDE`] apart.
pub const TARGET_BYTES: usize = ROW_STRIDE * HEIGHT;

/// The side of the square a pixel becomes on a screen `h` lines high: 8 at
/// 720, 12 at 1080, so that the picture takes the same part of either.
pub fn scale(h: u32) -> u32 {
    h / 90
}

/// The copy's pixel at `x`, `y` of a `w` x `h` screen, XRGB8888.
fn pixel(target: &[u8], x: u32, y: u32, (w, h): (u32, u32), background: u32) -> u32 {
    let s = scale(h);
    let (pw, ph) = (s * WIDTH as u32, s * HEIGHT as u32);
    let (x, y) = (x.wrapping_sub((w - pw) / 2), y.wrapping_sub((h - ph) / 2));
    if x >= pw || y >= ph {
        return background;
    }
    let at = (y / s) as usize * ROW_STRIDE + 4 * (x / s) as usize;
    u32::from(target[at]) << 16 | u32::from(target[at + 1]) << 8 | u32::from(target[at + 2])
}

/// The copy written to `fb`, `w` x `h` pixels without padding.
pub fn fill(fb: &mut [u32], target: &[u8], (w, h): (u32, u32), background: u32) {
    for (y, row) in (0..h).zip(fb.chunks_exact_mut(w as usize)) {
        for (x, p) in (0..w).zip(row) {
            *p = pixel(target, x, y, (w, h), background);
        }
    }
}

/// How many pixels of `fb` are not the copy's.
pub fn wrong(fb: &[u32], target: &[u8], (w, h): (u32, u32), background: u32) -> u32 {
    let rows = (0..h).zip(fb.chunks_exact(w as usize));
    let differ =
        |y, row: &[u32]| (0..w).zip(row).filter(|&(x, &p)| p != pixel(target, x, y, (w, h), background)).count();
    rows.map(|(y, row)| differ(y, row) as u32).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    const BG: u32 = 0x40_2000;

    #[test]
    fn every_target_pixel_is_a_square_and_the_first_line_is_on_top() {
        // each pixel its own colour: x, y, and a blue that is neither; alpha 0
        let mut target = vec![0u8; TARGET_BYTES];
        for (y, row) in target.chunks_mut(ROW_STRIDE).enumerate() {
            for (x, p) in row.chunks_mut(4).enumerate() {
                p.copy_from_slice(&[x as u8, 128 + y as u8, 7, 0]);
            }
        }
        for ((w, h), s) in [((1280, 720), 8), ((1920, 1080), 12)] {
            assert_eq!(scale(h), s);
            let mut fb = vec![0u32; (w * h) as usize];
            fill(&mut fb, &target, (w, h), BG);
            assert_eq!(wrong(&fb, &target, (w, h), BG), 0);
            let (x0, y0) = (w / 2 - 32 * s, h / 2 - 32 * s);
            let at = |x: u32, y: u32| fb[(y * w + x) as usize];
            assert_eq!([at(0, 0), at(x0 - 1, y0), at(x0, y0 - 1), at(w - 1, h - 1)], [BG; 4]);
            assert_eq!([at(x0 + 64 * s, y0), at(x0, y0 + 64 * s)], [BG; 2]);
            for (tx, ty) in [(0, 0), (63, 0), (0, 63), (63, 63), (24, 56)] {
                let want = tx << 16 | (128 + ty) << 8 | 7;
                for (dx, dy) in [(0, 0), (s - 1, 0), (0, s - 1), (s - 1, s - 1)] {
                    assert_eq!(at(x0 + s * tx + dx, y0 + s * ty + dy), want, "{tx},{ty}");
                }
            }
            assert_eq!(fb.iter().filter(|&&p| p != BG).count() as u32, 64 * 64 * s * s);
            fb[9] ^= 1;
            assert_eq!(wrong(&fb, &target, (w, h), BG), 1);
        }
    }
}
