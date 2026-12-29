// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The scenes' geometry, all of it from formulas.

use super::math::*;
use std::f64::consts::PI;

/// An indexed triangle mesh, counter-clockwise from outside.
#[derive(Clone, Default)]
pub struct Mesh {
    pub pos: Vec<V3>,
    pub n: Vec<V3>,
    pub uv: Vec<[f64; 2]>,
    /// The direction in which the first texture coordinate grows.
    pub tan: Vec<V3>,
    pub idx: Vec<u16>,
}

impl Mesh {
    /// The surface `f(u, v)` over the unit square, in `nu` x `nv` quads. The
    /// normal is that of the surface itself (from `f`'s differences, kept a
    /// little off the ends of `v`, where a sphere has its poles), on the
    /// side of (df/du) x (df/dv).
    pub fn surface(nu: usize, nv: usize, f: impl Fn(f64, f64) -> V3) -> Mesh {
        let mut m = Mesh::default();
        const H: f64 = 1e-4;
        for j in 0..=nv {
            for i in 0..=nu {
                let (u, v) = (i as f64 / nu as f64, j as f64 / nv as f64);
                let w = v.clamp(2e-3, 1.0 - 2e-3);
                let du = sub(f(u + H, w), f(u - H, w));
                let dv = sub(f(u, w + H), f(u, w - H));
                m.pos.push(f(u, v));
                m.n.push(norm(cross(du, dv)));
                m.tan.push(norm(du));
                m.uv.push([u, v]);
            }
        }
        let at = |i: usize, j: usize| (j * (nu + 1) + i) as u16;
        for j in 0..nv {
            for i in 0..nu {
                m.idx.extend([at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j), at(i + 1, j + 1), at(i, j + 1)]);
            }
        }
        assert!(m.pos.len() <= 65536);
        m
    }

    pub fn sphere(r: f64) -> Mesh {
        Mesh::surface(48, 32, move |u, v| mul(ball(u, v), r))
    }

    pub fn torus(big: f64, small: f64) -> Mesh {
        Mesh::surface(64, 32, move |u, v| {
            let (a, b) = (2.0 * PI * u, 2.0 * PI * v);
            let d = big + small * cos(b);
            [d * sin(a), small * sin(b), d * cos(a)]
        })
    }

    /// A square floor, `half` from its middle to its edges, facing up.
    pub fn floor(half: f64) -> Mesh {
        Mesh::surface(16, 16, move |u, v| [(2.0 * u - 1.0) * half, 0.0, (1.0 - 2.0 * v) * half])
    }

    /// The square from -1 to 1 facing +z: with no matrix, the whole picture.
    pub fn quad() -> Mesh {
        Mesh::surface(1, 1, |u, v| [2.0 * u - 1.0, 2.0 * v - 1.0, 0.0])
    }

    /// A box `h` from its middle to its sides.
    pub fn cube(h: V3) -> Mesh {
        let mut m = Mesh::default();
        let faces: [(V3, V3); 6] = [
            ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
            ([-1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
            ([0.0, 0.0, 1.0], [0.0, 1.0, 0.0]),
            ([0.0, 0.0, -1.0], [0.0, 1.0, 0.0]),
            ([1.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
            ([1.0, 0.0, 0.0], [0.0, 0.0, -1.0]),
        ];
        for (r, u) in faces {
            let n = cross(r, u);
            m.add(&Mesh::surface(1, 1, |a, b| {
                let p = add(add(mul(r, 2.0 * a - 1.0), mul(u, 2.0 * b - 1.0)), n);
                [p[0] * h[0], p[1] * h[1], p[2] * h[2]]
            }));
        }
        m
    }

    pub fn add(&mut self, o: &Mesh) {
        let first = self.pos.len() as u16;
        self.pos.extend(&o.pos);
        self.n.extend(&o.n);
        self.uv.extend(&o.uv);
        self.tan.extend(&o.tan);
        self.idx.extend(o.idx.iter().map(|i| i + first));
        assert!(self.pos.len() <= 65536);
    }

    /// Moved by `m` (a turn, a shift and a uniform scale).
    pub fn at(mut self, m: M4) -> Mesh {
        for p in &mut self.pos {
            *p = m.point(*p);
        }
        for d in self.n.iter_mut().chain(&mut self.tan) {
            *d = norm(m.dir(*d));
        }
        self
    }

    pub fn tiled(mut self, u: f64, v: f64) -> Mesh {
        for c in &mut self.uv {
            *c = [c[0] * u, c[1] * v];
        }
        self
    }

    /// The meshes as one.
    pub fn all(parts: &[Mesh]) -> Mesh {
        let mut m = Mesh::default();
        for p in parts {
            m.add(p);
        }
        m
    }
}

/// The unit sphere's point at (`u`, `v`): `v` 0 at the bottom, 1 at the top.
pub fn ball(u: f64, v: f64) -> V3 {
    let (a, b) = (2.0 * PI * u, PI * (v - 0.5));
    [cos(b) * sin(a), sin(b), cos(b) * cos(a)]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every triangle's winding agrees with its normals, and the normals of
    /// a closed shape point outwards.
    #[test]
    fn triangles_face_the_way_their_normals_do() {
        for (name, m) in [
            ("sphere", Mesh::sphere(1.0)),
            ("torus", Mesh::torus(1.0, 0.3)),
            ("cube", Mesh::cube([1.0, 2.0, 3.0])),
            ("floor", Mesh::floor(1.0)),
            ("quad", Mesh::quad()),
        ] {
            for t in m.idx.chunks(3) {
                let [a, b, c] = [0, 1, 2].map(|k| m.pos[usize::from(t[k])]);
                let face = cross(sub(b, a), sub(c, a));
                if dot(face, face) > 1e-12 {
                    assert!(dot(face, m.n[usize::from(t[0])]) > 0.0, "{name}");
                }
            }
        }
        let s = Mesh::sphere(1.0);
        assert!(s.pos.iter().zip(&s.n).all(|(p, n)| dot(*p, *n) > 0.99));
        assert_eq!(Mesh::floor(1.0).n[0].map(|v| v.round()), [0.0, 1.0, 0.0]);
        assert_eq!(Mesh::quad().n[0].map(|v| v.round()), [0.0, 0.0, 1.0]);
    }
}
