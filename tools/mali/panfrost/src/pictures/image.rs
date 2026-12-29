// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The scenes' textures, all of them from formulas: the "photograph" the
//! filters work on, the sky a cube map holds, the surfaces' patterns and a
//! stroke font. The first row of an image is its bottom, as GL has it.

use super::math::*;
use std::f64::consts::PI;

/// An RGBA8 image with its whole chain of levels (made here, not by
/// glGenerateMipmap, so that both programs sample the same bytes).
pub struct Image {
    pub w: usize,
    pub levels: Vec<Vec<u8>>,
}

pub fn byte(v: f64) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

impl Image {
    /// A square image of `w` (a power of two) from the colour at each
    /// texel's centre.
    pub fn new(w: usize, f: impl Fn(f64, f64) -> [f64; 4]) -> Image {
        let mut base = Vec::with_capacity(w * w * 4);
        for y in 0..w {
            for x in 0..w {
                base.extend(f((x as f64 + 0.5) / w as f64, (y as f64 + 0.5) / w as f64).map(byte));
            }
        }
        let mut levels = vec![base];
        let mut n = w;
        while n > 1 {
            let (from, half) = (&levels[levels.len() - 1], n / 2);
            let mut to = Vec::with_capacity(half * half * 4);
            for y in 0..half {
                for x in 0..half {
                    for c in 0..4 {
                        let at = |dx, dy| u32::from(from[((2 * y + dy) * n + 2 * x + dx) * 4 + c]);
                        to.push(((at(0, 0) + at(1, 0) + at(0, 1) + at(1, 1) + 2) / 4) as u8);
                    }
                }
            }
            levels.push(to);
            n = half;
        }
        Image { w, levels }
    }

    pub fn rgb(w: usize, f: impl Fn(f64, f64) -> V3) -> Image {
        Image::new(w, |u, v| {
            let c = f(u, v);
            [c[0], c[1], c[2], 1.0]
        })
    }

    /// A normal map of the heights `h` (repeating), `deep` times as steep.
    pub fn bumps(w: usize, deep: f64, h: impl Fn(f64, f64) -> f64) -> Image {
        let e = 1.0 / w as f64;
        Image::rgb(w, |u, v| {
            let dx = (h(u + e, v) - h(u - e, v)) / (2.0 * e) * deep;
            let dy = (h(u, v + e) - h(u, v - e)) / (2.0 * e) * deep;
            add(mul(norm([-dx, -dy, 1.0]), 0.5), [0.5; 3])
        })
    }
}

/// The picture the filters work on: a sun over hills and a lake, three
/// striped balloons, a chequered jetty.
pub fn photo(u: f64, v: f64) -> V3 {
    let mut c = mix([0.95, 0.72, 0.5], [0.16, 0.38, 0.75], smooth(0.35, 1.0, v));
    let sun = ((u - 0.78) * (u - 0.78) + (v - 0.8) * (v - 0.8)).sqrt();
    c = mix(c, [1.0, 0.95, 0.7], smooth(0.2, 0.05, sun) * 0.6);
    c = mix(c, [1.0, 1.0, 0.9], smooth(0.062, 0.056, sun));
    let cloud = smooth(0.5, 0.75, clouds(u * 0.7, v * 1.6, 5, 3)) * smooth(0.55, 0.8, v);
    c = mix(c, [1.0, 1.0, 1.0], cloud * 0.8);
    for (k, (base, high, tint)) in
        [(0.42, 0.22, [0.45, 0.5, 0.66]), (0.36, 0.16, [0.24, 0.42, 0.3]), (0.3, 0.1, [0.12, 0.28, 0.12])]
            .into_iter()
            .enumerate()
    {
        let ridge = base + high * (clouds(u * 0.5 + 0.1, 0.3 * k as f64 + 0.15, 6, 20 + k as u32) - 0.35);
        let tint = mul(tint, 0.85 + 0.3 * clouds(u, v, 32, 9));
        c = mix(c, tint, smooth(ridge + 0.002, ridge - 0.002, v));
    }
    if v < 0.27 {
        let ripple = noise(u * 10.0, v * 90.0, 1024, 5);
        c = mix([0.1, 0.25, 0.42], [0.85, 0.68, 0.5], 0.25 + 0.5 * v / 0.27 * ripple);
    }
    /* the jetty, in perspective: its tiles grow towards the viewer */
    if v < 0.2 {
        let z = 0.04 / (0.24 - v);
        let x = (u - 0.35) * z * 14.0;
        if x.abs() < 2.0 {
            let dark = ((x + 8.0).floor() + (z * 24.0).floor()) as i64 % 2 == 0;
            c = if dark { [0.25, 0.14, 0.1] } else { [0.93, 0.86, 0.7] };
        }
    }
    for (x, y, r, tint) in [
        (0.25, 0.68, 0.13, [0.9, 0.15, 0.12]),
        (0.52, 0.56, 0.085, [0.1, 0.6, 0.25]),
        (0.66, 0.4, 0.05, [0.95, 0.8, 0.1]),
    ] {
        let (dx, dy) = ((u - x) / r, (v - y) / r);
        let d = dx * dx + dy * dy;
        if d < 1.0 {
            let z = (1.0 - d).sqrt();
            let stripe = dx / (1.0 - dy * dy).sqrt().max(0.05);
            let body = if ((stripe + 1.0) * 3.5).floor() as i64 % 2 == 0 { tint } else { [0.96, 0.94, 0.9] };
            let light = (0.55 * dx + 0.6 * dy + 0.58 * z).max(0.0);
            c = mul(body, 0.35 + 0.65 * light);
            c = mix(c, [1.0; 3], pow(light, 30.0) * 0.6);
        }
        let (bx, by) = (dx.abs(), dy + 1.35);
        if bx < 0.16 && by.abs() < 0.12 {
            c = [0.4, 0.25, 0.1];
        } else if dy < -0.9 && dy > -1.25 && (bx - 0.14).abs() < 0.02 {
            c = [0.2, 0.15, 0.1];
        }
    }
    c
}

/// The world a cube map shows: a sun, clouds, a ring of hills and a
/// chequered plain, so a reflection can be told from a plain gradient.
pub fn sky(d: V3) -> V3 {
    let d = norm(d);
    let sun = dot(d, norm([0.5, 0.55, 0.65]));
    if d[1] >= 0.0 {
        let mut c = mix([0.8, 0.86, 0.92], [0.12, 0.3, 0.7], pow(d[1], 0.6));
        let (x, z) = (d[0] / (d[1] + 0.25), d[2] / (d[1] + 0.25));
        let cloud = smooth(0.5, 0.72, clouds(x * 0.12 + 0.5, z * 0.12 + 0.5, 8, 40)) * smooth(0.02, 0.2, d[1]);
        c = mix(c, [1.0; 3], cloud * 0.85);
        c = mix(c, [1.0, 0.9, 0.6], smooth(0.9, 1.0, sun) * 0.7);
        c = mix(c, [1.0, 1.0, 0.95], smooth(0.990, 0.993, sun));
        let ridge = 0.1 + 0.05 * d[0] * d[2] * 2.0 + 0.04 * noise((d[0] + 1.0) * 9.0, (d[2] + 1.0) * 9.0, 1024, 7);
        return mix(c, [0.25, 0.3, 0.42], smooth(ridge + 0.004, ridge - 0.004, d[1]));
    }
    let (x, z) = (d[0] / -d[1], d[2] / -d[1]);
    let odd = (x.floor() + z.floor()) as i64 % 2 != 0;
    let tile = if odd { [0.75, 0.45, 0.25] } else { [0.95, 0.9, 0.8] };
    mix([0.55, 0.5, 0.45], tile, smooth(0.0, 0.25, -d[1]))
}

/// Face `face` of the sky's cube map (GL's order), a level of `w` texels a
/// side: the direction of each texel as the GL ES specification's table of
/// the faces' axes gives it.
pub fn sky_face(face: usize, w: usize) -> Vec<u8> {
    let mut o = Vec::with_capacity(w * w * 4);
    for y in 0..w {
        for x in 0..w {
            let s = 2.0 * (x as f64 + 0.5) / w as f64 - 1.0;
            let t = 2.0 * (y as f64 + 0.5) / w as f64 - 1.0;
            let c = sky(cube_dir(face, s, t));
            o.extend([byte(c[0]), byte(c[1]), byte(c[2]), 255]);
        }
    }
    o
}

fn cube_dir(face: usize, s: f64, t: f64) -> V3 {
    match face {
        0 => [1.0, -t, -s],
        1 => [-1.0, -t, s],
        2 => [s, 1.0, t],
        3 => [s, -1.0, -t],
        4 => [s, -t, 1.0],
        _ => [-s, -t, -1.0],
    }
}

/// Bricks: (how far from the joint, 0 in it to 1, a number for the brick).
fn brick(u: f64, v: f64) -> (f64, f64) {
    let (x, y) = (u * 4.0, v * 8.0);
    let x = x + 0.5 * (y.floor().rem_euclid(2.0));
    let (fx, fy) = (x - x.floor(), y - y.floor());
    let edge = (fx.min(1.0 - fx) * 2.0).min(fy.min(1.0 - fy));
    (smooth(0.04, 0.12, edge), cell((x.floor() as i64).rem_euclid(4), (y.floor() as i64).rem_euclid(8), 11))
}

pub fn brick_height(u: f64, v: f64) -> f64 {
    let (b, k) = brick(u, v);
    b * (0.8 + 0.2 * k)
}

pub fn brick_colour(u: f64, v: f64) -> V3 {
    let (b, k) = brick(u, v);
    let grain = 0.8 + 0.3 * clouds(u, v, 16, 12);
    let face = mul(mix([0.7, 0.25, 0.15], [0.85, 0.45, 0.25], k), grain);
    mix(mul([0.75, 0.73, 0.68], grain), face, b)
}

pub fn chequer(n: f64, a: V3, b: V3) -> impl Fn(f64, f64) -> V3 {
    move |u, v| if ((u * n).floor() + (v * n).floor()) as i64 % 2 == 0 { a } else { b }
}

/// Round studs, `n` a side, each half a ball.
pub fn studs(n: f64) -> impl Fn(f64, f64) -> f64 {
    move |u, v| {
        let (x, y) = (u * n, v * n);
        let (dx, dy) = (x - x.floor() - 0.5, y - y.floor() - 0.5);
        let r = 1.0 - (dx * dx + dy * dy) / 0.16;
        r.max(0.0).sqrt() * 0.4 / n
    }
}

/* ---- the stroke font ---------------------------------------------------- */

/// A character's strokes: polylines (separated by spaces) of points, two
/// digits each, on a grid 4 wide and 6 high with its origin at the bottom
/// left.
fn strokes(c: char) -> &'static str {
    match c.to_ascii_uppercase() {
        'A' => "00042644 40440000 0343",
        'B' => "0006364433 0333423100 33423100",
        'C' => "4536160501103041",
        'D' => "0006264442200000",
        'E' => "46060040 0333",
        'F' => "460600 0333",
        'G' => "4536160501103041432333",
        'H' => "0006 4046 0343",
        'I' => "1636 2620 1030",
        'J' => "4641301001",
        'K' => "0006 460240 0340",
        'L' => "060040",
        'M' => "0006234640",
        'N' => "00064046",
        'O' => "1636454130100105 0516",
        'P' => "000636454433 3303",
        'Q' => "163645413010010516 2240",
        'R' => "000636454433 3303 2340",
        'S' => "453616050413334241301001",
        'T' => "0646 2620",
        'U' => "060110304146",
        'V' => "062046",
        'W' => "0610233046",
        'X' => "0046 0640",
        'Y' => "062346 2320",
        'Z' => "06460040",
        '0' => "163645413010010516 1135",
        '1' => "152620 1030",
        '2' => "0516364544000040",
        '3' => "0516364544334241301001 1333",
        '4' => "3036024202 0242",
        '5' => "460603334241301001",
        '6' => "4536160501103041423303",
        '7' => "064610",
        '8' => "163645443313040516 1333424130100102 0213",
        '9' => "0110304145361605041343",
        '-' => "1333",
        '.' => "2021",
        '/' => "0046",
        '_' => "0040",
        ':' => "2122 2425",
        _ => "",
    }
}

/// The distance from (`x`, `y`) to `text`'s strokes, in the font's units (a
/// character's cell is 6 wide, the text starts at the origin).
pub fn text_distance(text: &str, x: f64, y: f64) -> f64 {
    let mut best = 1e9;
    let near = ((x + 1.0) / 6.0).floor() as i64;
    for (i, c) in text.chars().enumerate() {
        if (i as i64 - near).abs() > 1 {
            continue;
        }
        for line in strokes(c).split(' ').filter(|l| !l.is_empty()) {
            let p: Vec<[f64; 2]> = line
                .as_bytes()
                .chunks(2)
                .map(|d| [f64::from(d[0] - b'0') + 6.0 * i as f64, f64::from(d[1] - b'0')])
                .collect();
            for s in p.windows(2) {
                let (dx, dy) = (s[1][0] - s[0][0], s[1][1] - s[0][1]);
                let len = dx * dx + dy * dy;
                let t = if len > 0.0 { (((x - s[0][0]) * dx + (y - s[0][1]) * dy) / len).clamp(0.0, 1.0) } else { 0.0 };
                let (ex, ey) = (x - s[0][0] - t * dx, y - s[0][1] - t * dy);
                best = (ex * ex + ey * ey).min(best);
            }
        }
    }
    best.sqrt()
}

/// How round a ball is lit, for the particle's sprite: 1 in the middle, 0
/// at the edge.
pub fn puff(u: f64, v: f64) -> f64 {
    let d = 2.0 * ((u - 0.5) * (u - 0.5) + (v - 0.5) * (v - 0.5)).sqrt();
    smooth(1.0, 0.1, d)
}

/// Heights in [0, 1] of a landscape over the unit square (not repeating):
/// an island with a peak.
pub fn land(u: f64, v: f64) -> f64 {
    let (x, y) = (2.0 * u - 1.0, 2.0 * v - 1.0);
    let island = smooth(1.15, 0.1, (x * x + y * y).sqrt());
    let rough = clouds(u * 0.99, v * 0.99, 4, 60);
    (island * (0.25 + 0.95 * rough)).clamp(0.0, 1.0)
}

/// Heights of a tray of domes and rings that repeats every unit.
pub fn tray(u: f64, v: f64) -> f64 {
    let (x, y) = (u - u.floor() - 0.5, v - v.floor() - 0.5);
    let d = (x * x + y * y).sqrt();
    let ring = smooth(0.06, 0.03, (d - 0.36).abs()) * 0.18;
    let dome = (1.0 - d * d / 0.04).max(0.0).sqrt() * 0.2;
    let wave = 0.02 * (sin(2.0 * PI * x * 4.0) * sin(2.0 * PI * y * 4.0) + 1.0);
    ring.max(dome).max(wave)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_letter_and_digit_has_strokes_inside_its_cell() {
        for c in ('A'..='Z').chain('0'..='9').chain("-./_:".chars()) {
            let s = strokes(c);
            assert!(!s.is_empty(), "{c}");
            for l in s.split(' ') {
                assert!(l.len() >= 4 && l.len() % 2 == 0, "{c}: {l}");
                for p in l.as_bytes().chunks(2) {
                    assert!((b'0'..=b'4').contains(&p[0]) && (b'0'..=b'6').contains(&p[1]), "{c}: {l}");
                }
            }
        }
        assert!(text_distance("AL", 6.0, 3.0) < 1e-9);
        assert!(text_distance("AL", 9.0, 5.0) > 1.0);
    }

    #[test]
    fn an_image_ends_in_the_mean_of_its_texels() {
        let i = Image::rgb(8, chequer(2.0, [1.0; 3], [0.0; 3]));
        assert_eq!(i.levels.len(), 4);
        assert_eq!(i.levels[3], [128, 128, 128, 255]);
    }
}
