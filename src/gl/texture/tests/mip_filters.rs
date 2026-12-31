// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The CPU mipmap filters' output against the loops they replaced, which
//! filtered out of the texture and stored a byte or a texel at a time.

use super::*;

/// The 8-bit filter as it was.
fn old_box_row_u8(texels: &mut [u8], (r0, r1): (usize, usize), two_rows: bool, dst: usize, dw: usize, bpp: usize) {
    for p in 0..dw {
        for ch in 0..bpp {
            let (i, j) = (r0 + 2 * p * bpp + ch, r1 + 2 * p * bpp + ch);
            let mut sum = texels[i] as u32 + texels[i + bpp] as u32;
            texels[dst + p * bpp + ch] = if two_rows {
                sum += texels[j] as u32 + texels[j + bpp] as u32;
                ((sum + 2) / 4) as u8
            } else {
                sum.div_ceil(2) as u8
            };
        }
    }
}

/// The GPU's sample as it was.
fn old_step_gpu_sample(
    texels: &mut [u8],
    (src, sp, w, h): (usize, usize, usize, usize),
    (dst, dp, dw, dh): (usize, usize, usize, usize),
) {
    let tap = |x: usize, n: usize, dn: usize| -> (usize, usize, f32) {
        let num = (2 * x + 1) * n - dn;
        let i0 = (num / (2 * dn)).min(n - 1);
        let f = (num % (2 * dn)) as f32 / (2 * dn) as f32;
        (i0, (i0 + 1).min(n - 1), f)
    };
    for y in 0..dh {
        let (y0, y1, fy) = tap(y, h, dh);
        for x in 0..dw {
            let (x0, x1, fx) = tap(x, w, dw);
            for ch in 0..4 {
                let at = |yy: usize, xx: usize| f32::from(texels[src + (yy * sp + xx) * 4 + ch]);
                let top = at(y0, x0) * (1.0 - fx) + at(y0, x1) * fx;
                let bottom = at(y1, x0) * (1.0 - fx) + at(y1, x1) * fx;
                let v = top * (1.0 - fy) + bottom * fy;
                texels[dst + (y * dp + x) * 4 + ch] = (v + 0.5).min(255.0) as u8;
            }
        }
    }
}

/// The other formats' row filter as it was.
fn old_box_row(texels: &mut [u8], rows: &[usize], bx: usize, dst: usize, dw: usize, f: MipTexel) {
    let MipTexel { bpp, comps, srgb, rgb10a2 } = f;
    let csize = bpp / comps;
    for p in 0..dw {
        let mut srcs = [0usize; 8];
        let mut k = 0;
        for &r in rows {
            for i in 0..bx {
                srcs[k] = r + (p * bx + i) * bpp;
                k += 1;
            }
        }
        let d = dst + p * bpp;
        if rgb10a2 {
            let word = box_average_rgb10a2(texels, &srcs[..k]);
            texels[d..d + 4].copy_from_slice(&word);
            continue;
        }
        for ch in 0..comps {
            let mut out = [0u8; 4];
            box_average(texels, &mut out[..csize], &srcs[..k], ch * csize, srgb && ch < 3);
            texels[d + ch * csize..][..csize].copy_from_slice(&out[..csize]);
        }
    }
}

/// `n` bytes of a fixed pseudo-random sequence (xorshift), with a run of
/// 0xff at the start, where the sums are largest.
fn noise(n: usize, seed: u32) -> Vec<u8> {
    let mut x = seed | 1;
    let mut v: Vec<u8> = (0..n)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            (x >> 11) as u8
        })
        .collect();
    let ff = n.min(64);
    v[..ff].fill(0xff);
    v
}

/// Destination widths around one texel and the chunks of the filters.
const WIDTHS: [usize; 14] = [1, 2, 3, 4, 7, 31, 126, 127, 128, 129, 255, 256, 257, 700];

#[test]
fn the_8_bit_filter_is_the_old_one_for_every_width_and_channel_count() {
    for bpp in 1..=4 {
        for dw in WIDTHS {
            /* an even source level, and an odd one whose last texel drops */
            for w in [2 * dw, 2 * dw + 1] {
                for two_rows in [false, true] {
                    /* rows and output at odd byte offsets, with guards */
                    let r0 = 1;
                    let r1 = r0 + w * bpp;
                    let dst = r1 + w * bpp + 3;
                    let mut new = noise(dst + dw * bpp + 5, (bpp * 1000 + w) as u32);
                    let mut old = new.clone();
                    mip_box_row_u8(&mut new, (r0, r1), two_rows, dst, dw, bpp);
                    old_box_row_u8(&mut old, (r0, r1), two_rows, dst, dw, bpp);
                    assert!(new == old, "bpp {bpp} w {w} two_rows {two_rows}");
                }
            }
        }
    }
}

#[test]
fn the_gpu_sample_is_the_old_one_on_odd_even_and_one_texel_levels() {
    let sides = [1usize, 2, 3, 4, 5, 9, 37, 64, 75];
    let widths = sides.into_iter().chain([251, 252, 253, 254, 255, 257, 601]);
    for w in widths {
        for h in sides {
            let (dw, dh) = ((w / 2).max(1), (h / 2).max(1));
            /* padded pitches */
            let (sp, dp) = (w + 1, dw + 3);
            let (src, dst) = (0, sp * h * 4);
            let mut new = noise(dst + dp * dh * 4, (w * 1000 + h) as u32);
            let mut old = new.clone();
            mip_step_gpu_sample(&mut new, (src, sp, w, h), (dst, dp, dw, dh));
            old_step_gpu_sample(&mut old, (src, sp, w, h), (dst, dp, dw, dh));
            assert!(new == old, "{w}x{h}");
        }
    }
}

#[test]
fn the_row_filter_is_the_old_one_for_every_format_and_shape() {
    let formats = [
        /* bpp, comps, srgb, rgb10a2 */
        (1, 1, false, false),
        (2, 2, false, false),
        (3, 3, false, false),
        (4, 4, false, false),
        (4, 4, true, false),
        (4, 1, false, true),
        (8, 4, false, false),
        (2, 1, false, false),
        (4, 1, false, false),
    ];
    for (bpp, comps, srgb, rgb10a2) in formats {
        let f = MipTexel { bpp, comps, srgb, rgb10a2 };
        for dw in WIDTHS {
            for bx in [1, 2] {
                for count in [1, 2, 4] {
                    let row = dw * bx * bpp + 1;
                    let rows = [1, 1 + row, 1 + 2 * row, 1 + 3 * row];
                    let dst = 1 + count * row;
                    let mut new = noise(dst + dw * bpp + 5, (bpp * 10000 + dw * 8 + bx + count) as u32);
                    let mut old = new.clone();
                    mip_box_row(&mut new, &rows[..count], bx, dst, dw, f);
                    old_box_row(&mut old, &rows[..count], bx, dst, dw, f);
                    assert!(new == old, "bpp {bpp} comps {comps} srgb {srgb} dw {dw} bx {bx} rows {count}");
                }
            }
        }
    }
}
