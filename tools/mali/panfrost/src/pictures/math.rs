// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The arithmetic of the scenes. The two programs are linked with different
//! C libraries (pf_app statically, mesa_app with the board's), whose `sin`
//! or `pow` may differ in the last bit; these use only what IEEE 754 rounds
//! exactly (+ - * / and the square root), so both programs, and the host,
//! make the same bytes. Nothing here calls `f64::sin` or its like.

use std::f64::consts::{LN_2, PI};

pub type V3 = [f64; 3];

pub fn sin(x: f64) -> f64 {
    let mut r = x - (x / (2.0 * PI)).round() * 2.0 * PI;
    if r > PI / 2.0 {
        r = PI - r;
    } else if r < -PI / 2.0 {
        r = -PI - r;
    }
    let (mut term, mut sum) = (r, r);
    for k in 1..12 {
        let n = f64::from(2 * k);
        term *= -r * r / (n * (n + 1.0));
        sum += term;
    }
    sum
}

pub fn cos(x: f64) -> f64 {
    sin(x + PI / 2.0)
}

pub fn exp(x: f64) -> f64 {
    if x < -700.0 {
        return 0.0;
    }
    let k = (x / LN_2).round();
    let r = x - k * LN_2;
    let (mut term, mut sum) = (1.0, 1.0);
    for n in 1..18 {
        term *= r / f64::from(n);
        sum += term;
    }
    sum * f64::from_bits(((1023 + k as i64) as u64) << 52)
}

pub fn ln(x: f64) -> f64 {
    let bits = x.to_bits();
    let e = ((bits >> 52) & 0x7ff) as i64 - 1023;
    let m = f64::from_bits((bits & ((1 << 52) - 1)) | (1023 << 52));
    let t = (m - 1.0) / (m + 1.0);
    let (mut p, mut sum) = (t, 0.0);
    for k in 0..24 {
        sum += p / f64::from(2 * k + 1);
        p *= t * t;
    }
    2.0 * sum + e as f64 * LN_2
}

pub fn pow(x: f64, y: f64) -> f64 {
    if x <= 0.0 {
        0.0
    } else {
        exp(y * ln(x))
    }
}

pub fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
pub fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
pub fn mul(a: V3, k: f64) -> V3 {
    [a[0] * k, a[1] * k, a[2] * k]
}
pub fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
pub fn norm(a: V3) -> V3 {
    let l = dot(a, a).sqrt();
    if l > 0.0 {
        mul(a, 1.0 / l)
    } else {
        a
    }
}
pub fn mix(a: V3, b: V3, t: f64) -> V3 {
    add(mul(a, 1.0 - t), mul(b, t))
}
pub fn smooth(a: f64, b: f64, x: f64) -> f64 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// A column-major 4x4 matrix, as GL takes it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct M4(pub [[f64; 4]; 4]);

impl M4 {
    pub const ID: M4 = M4([[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]]);

    pub fn shift(t: V3) -> M4 {
        let mut m = M4::ID;
        m.0[3] = [t[0], t[1], t[2], 1.0];
        m
    }
    pub fn scale(s: V3) -> M4 {
        let mut m = M4::ID;
        for (i, v) in s.into_iter().enumerate() {
            m.0[i][i] = v;
        }
        m
    }
    /// A turn by `a` radians about the unit axis `k`.
    pub fn turn(k: V3, a: f64) -> M4 {
        let (s, c) = (sin(a), cos(a));
        let mut m = M4::ID;
        for i in 0..3 {
            let mut e = [0.0; 3];
            e[i] = 1.0;
            let v = add(add(mul(e, c), mul(cross(k, e), s)), mul(k, k[i] * (1.0 - c)));
            m.0[i] = [v[0], v[1], v[2], 0.0];
        }
        m
    }
    pub fn view(eye: V3, at: V3) -> M4 {
        let b = norm(sub(eye, at));
        let r = norm(cross([0.0, 1.0, 0.0], b));
        let u = cross(b, r);
        let mut m = M4::ID;
        for i in 0..3 {
            m.0[i] = [r[i], u[i], b[i], 0.0];
        }
        m.0[3] = [-dot(r, eye), -dot(u, eye), -dot(b, eye), 1.0];
        m
    }
    /// A square picture's perspective, `fov` degrees high.
    pub fn lens(fov: f64, near: f64, far: f64) -> M4 {
        let half = fov * PI / 360.0;
        let f = cos(half) / sin(half);
        M4([
            [f, 0.0, 0.0, 0.0],
            [0.0, f, 0.0, 0.0],
            [0.0, 0.0, (far + near) / (near - far), -1.0],
            [0.0, 0.0, 2.0 * far * near / (near - far), 0.0],
        ])
    }
    /// A box `half` wide and high seen along -z from `near` to `far`.
    pub fn ortho(half: f64, near: f64, far: f64) -> M4 {
        let mut m = M4::scale([1.0 / half, 1.0 / half, -2.0 / (far - near)]);
        m.0[3][2] = -(far + near) / (far - near);
        m
    }
    pub fn point(&self, p: V3) -> V3 {
        let v = self.apply([p[0], p[1], p[2], 1.0]);
        [v[0], v[1], v[2]]
    }
    pub fn dir(&self, p: V3) -> V3 {
        let v = self.apply([p[0], p[1], p[2], 0.0]);
        [v[0], v[1], v[2]]
    }
    fn apply(&self, p: [f64; 4]) -> [f64; 4] {
        let mut o = [0.0; 4];
        for (c, k) in self.0.iter().zip(p) {
            for r in 0..4 {
                o[r] += c[r] * k;
            }
        }
        o
    }
    pub fn flat(&self) -> Vec<f32> {
        self.0.iter().flatten().map(|&v| v as f32).collect()
    }
    /// The upper 3x3, the normals' matrix of a turn and a uniform scale.
    pub fn flat3(&self) -> Vec<f32> {
        self.0[..3].iter().flat_map(|c| c[..3].iter().map(|&v| v as f32)).collect()
    }
}

impl std::ops::Mul for M4 {
    type Output = M4;
    fn mul(self, o: M4) -> M4 {
        M4(o.0.map(|c| self.apply(c)))
    }
}

/// A number in [0, 1) for a cell of the lattice.
pub fn cell(x: i64, y: i64, seed: u32) -> f64 {
    let mut h =
        (x as u32).wrapping_mul(0x9e37_79b1) ^ (y as u32).wrapping_mul(0x85eb_ca77) ^ seed.wrapping_mul(0xc2b2_ae3d);
    for _ in 0..2 {
        h = (h ^ (h >> 15)).wrapping_mul(0x2c1b_3c6d);
        h ^= h >> 13;
    }
    f64::from(h) / 4_294_967_296.0
}

/// Smooth noise in [0, 1) that repeats every `period` lattice cells.
pub fn noise(x: f64, y: f64, period: i64, seed: u32) -> f64 {
    let (cx, cy) = (x.floor(), y.floor());
    let (fx, fy) = (smooth(0.0, 1.0, x - cx), smooth(0.0, 1.0, y - cy));
    let at = |dx: i64, dy: i64| cell((cx as i64 + dx).rem_euclid(period), (cy as i64 + dy).rem_euclid(period), seed);
    let low = at(0, 0) * (1.0 - fx) + at(1, 0) * fx;
    let high = at(0, 1) * (1.0 - fx) + at(1, 1) * fx;
    low * (1.0 - fy) + high * fy
}

/// Four octaves of [`noise`] over the unit square, repeating at its edges.
pub fn clouds(u: f64, v: f64, period: i64, seed: u32) -> f64 {
    let (mut sum, mut share, mut p) = (0.0, 0.5, period);
    for o in 0..4 {
        sum += share * noise(u * p as f64, v * p as f64, p, seed + o);
        share *= 0.5;
        p *= 2;
    }
    sum / 0.9375
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_functions_are_the_c_librarys_to_nine_digits() {
        for i in -400..400 {
            let x = f64::from(i) * 0.037;
            assert!((sin(x) - x.sin()).abs() < 1e-9, "sin {x}");
            assert!((cos(x) - x.cos()).abs() < 1e-9, "cos {x}");
            assert!((exp(x) / x.exp() - 1.0).abs() < 1e-9, "exp {x}");
            let y = x.abs() + 0.01;
            assert!((ln(y) - y.ln()).abs() < 1e-9, "ln {y}");
            assert!((pow(y, 2.2) / y.powf(2.2) - 1.0).abs() < 1e-9, "pow {y}");
        }
    }

    #[test]
    fn a_view_puts_the_eye_at_the_origin_and_the_target_ahead() {
        let m = M4::view([1.0, 2.0, 3.0], [0.0, 0.5, 0.0]);
        let e = m.point([1.0, 2.0, 3.0]);
        assert!(dot(e, e) < 1e-20);
        let a = m.point([0.0, 0.5, 0.0]);
        assert!(a[0].abs() < 1e-12 && a[1].abs() < 1e-12 && a[2] < 0.0);
    }
}
