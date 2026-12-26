// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The picture of the Orange Pi Zero 2W's display probe (opi_disp_bars):
//! eight vertical bars, a white line one pixel wide around the edge, and a
//! black block with a white quarter in the top left corner. A mirrored,
//! turned, shifted, cropped or byte-swapped picture shows as such.

/// The bars from the left, XRGB8888: red first, so that red and blue swapped
/// is seen at once.
pub const BARS: [u32; 8] = [
    0x00ff_0000, // red
    0x0000_ff00, // green
    0x0000_00ff, // blue
    0x0000_ffff, // cyan
    0x00ff_00ff, // magenta
    0x00ff_ff00, // yellow
    0x0080_8080, // grey
    0x0000_0000, // black
];
const WHITE: u32 = 0x00ff_ffff;
const BLACK: u32 = 0;

/// The pixel at `x`, `y` of a `w` x `h` picture.
pub fn pixel(x: u32, y: u32, w: u32, h: u32) -> u32 {
    if x == 0 || y == 0 || x == w - 1 || y == h - 1 {
        return WHITE;
    }
    // the block: a quarter of the height on each side; its own top left
    // quarter is white
    let side = h / 4;
    if x <= side && y <= side {
        return if x <= side / 2 && y <= side / 2 { WHITE } else { BLACK };
    }
    BARS[(x * 8 / w) as usize]
}

/// The picture written to `fb`, `w` x `h` pixels without padding.
pub fn fill(fb: &mut [u32], w: u32, h: u32) {
    for (y, row) in (0..h).zip(fb.chunks_exact_mut(w as usize)) {
        for (x, p) in (0..w).zip(row) {
            *p = pixel(x, y, w, h);
        }
    }
}

/// How many pixels of `fb` are not the picture's.
pub fn wrong(fb: &[u32], w: u32, h: u32) -> u32 {
    let rows = (0..h).zip(fb.chunks_exact(w as usize));
    rows.map(|(y, row)| (0..w).zip(row).filter(|&(x, &p)| p != pixel(x, y, w, h)).count() as u32).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_picture_has_no_symmetry() {
        for (w, h) in [(1280, 720), (1920, 1080)] {
            let mut fb = vec![0x1234_5678; (w * h) as usize];
            fill(&mut fb, w, h);
            assert_eq!(wrong(&fb, w, h), 0);
            let differs = |f: &dyn Fn(u32, u32) -> u32| (0..h).any(|y| (0..w).any(|x| pixel(x, y, w, h) != f(x, y)));
            assert!(differs(&|x, y| pixel(w - 1 - x, y, w, h)), "mirrored");
            assert!(differs(&|x, y| pixel(x, h - 1 - y, w, h)), "upside down");
            assert!(differs(&|x, y| pixel(w - 1 - x, h - 1 - y, w, h)), "turned");
            assert!(differs(&|x, y| pixel(x, y, w, h).swap_bytes() >> 8), "red and blue swapped");
            fb[5] ^= 1;
            assert_eq!(wrong(&fb, w, h), 1);
        }
    }

    #[test]
    fn the_edge_the_block_and_the_bars_are_where_they_should_be() {
        let p = |x, y| pixel(x, y, 1280, 720);
        for (x, y) in [(0, 0), (1279, 0), (0, 719), (1279, 719), (640, 0), (1279, 360)] {
            assert_eq!(p(x, y), WHITE);
        }
        assert_eq!((p(1, 1), p(90, 90), p(91, 90), p(180, 180), p(181, 180)), (WHITE, WHITE, BLACK, BLACK, BARS[1]));
        let seen: Vec<u32> = (0..8).map(|i| p(i * 160 + 80, 500)).collect();
        assert_eq!(seen, BARS);
    }
}
