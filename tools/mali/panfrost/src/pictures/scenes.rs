// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The scenes: one for each of the 36 effects of tools/mali/testdata/app
//! (scenes30.rs has the 30 of testdata/app30), with geometry, textures and uniforms that make the effect visible. A
//! scene is set up once (programs, buffers, textures, the uniforms that do
//! not change) and gives the closure that draws a frame.

use super::draw::*;
use super::gl::*;
use super::image::*;
use super::math::*;
use super::mesh::*;
use std::f64::consts::PI;

pub type Setup = fn(&Cx) -> Result<Frame, String>;

/// One picture: a scene with the highp or the mediump shaders.
pub struct Scene {
    pub name: &'static str,
    pub vs: &'static str,
    pub fs: &'static str,
    pub setup: Setup,
}

macro_rules! scenes {
    ($dir:literal $list:ident $($f:ident)*) => {
        /// This file's pictures, in name order.
        pub const $list: &[Scene] = &[$(
            scenes!(@one $dir $f "_h"),
            scenes!(@one $dir $f "_m"),
        )*];
    };
    (@one $dir:literal $f:ident $p:literal) => {
        Scene {
            name: concat!(stringify!($f), $p),
            vs: include_str!(concat!("../../../testdata/", $dir, "/", stringify!($f), $p, ".vert")),
            fs: include_str!(concat!("../../../testdata/", $dir, "/", stringify!($f), $p, ".frag")),
            setup: $f,
        }
    };
}

/// Every picture: those of testdata/app, those of testdata/app30, the one of
/// slots.rs, those of names.rs, those of several render targets, those of
/// the slices of 3D textures, then those of functions.rs.
pub fn all() -> impl Iterator<Item = &'static Scene> {
    let more = super::slots::SLOTS.iter().chain(super::names::NAMES).chain(super::targets::TARGETS);
    let more = more.chain(super::volumes::VOLUMES).chain(super::functions::FUNCTIONS);
    APP.iter().chain(super::scenes30::MORE).chain(more)
}

scenes! { "app" APP
    bill blur dither envmap fog gauss glass grade hsv inst kernel lut
    mandel march morph nmap noise openness parallax particles pbr pcf
    phong roundrect sdftext shadow skin skybox sobel spot ssao terrain
    tone toon vignette water
}

/// The two spellings of the usual attributes and matrices in the shaders.
const SHORT: [&str; 3] = ["a_pos", "a_n", "a_uv"];
pub(super) const LONG: [&str; 3] = ["a_pos", "a_normal", "a_uv"];
const MVP: [&str; 3] = ["mvp", "model", "nmat"];
const VIEW_PROJ: [&str; 3] = ["u_viewProj", "u_model", "u_normalMat"];
pub(super) const DARK: [f32; 3] = [0.08, 0.09, 0.12];
pub(super) const UP: V3 = [0.0, 1.0, 0.0];

pub(super) fn camera(eye: V3, at: V3, fov: f64) -> M4 {
    M4::lens(fov, 0.1, 60.0) * M4::view(eye, at)
}

/// A torus standing over a ball, tilted: the shape the lit scenes share.
pub(super) fn ornament() -> Mesh {
    Mesh::all(&[Mesh::torus(0.95, 0.26).at(M4::turn(norm([1.0, 0.0, 0.35]), 0.9)), Mesh::sphere(0.52)])
}

/// A floor with a torus, a ball and a box on it: what casts shadows.
pub(super) fn courtyard() -> Mesh {
    Mesh::all(&[
        Mesh::floor(3.0),
        Mesh::torus(0.6, 0.18).at(M4::shift([-0.9, 0.85, 0.2]) * M4::turn([1.0, 0.0, 0.0], 1.25)),
        Mesh::sphere(0.5).at(M4::shift([0.75, 0.5, 0.9])),
        Mesh::cube([0.35, 0.8, 0.35]).at(M4::shift([0.9, 0.8, -0.9]) * M4::turn(UP, 0.12)),
    ])
}

pub(super) const YARD_EYE: V3 = [0.6, 4.2, 5.6];
pub(super) const YARD_AT: V3 = [0.0, 0.3, 0.0];

/// The light the courtyard is seen from for its shadow map, and its
/// direction.
fn yard_light() -> (M4, V3) {
    let d = norm([-0.55, 1.0, 0.45]);
    (M4::ortho(3.6, 1.0, 41.0) * M4::view(mul(d, 7.0), [0.0; 3]), d)
}

pub(super) fn photo_image() -> Image {
    let mut i = Image::rgb(SIZE, photo);
    i.levels.truncate(1);
    i
}

/// The whole-screen filters over the photograph: a triangle pair of
/// `a_pos`, the picture in `name`, and the filter's own uniforms.
fn filter(c: &Cx, name: &str, set: impl Fn(&Cx, u32)) -> Result<Frame, String> {
    let p = c.program()?;
    let v = c.vao(p, &[("a_pos", 2, vec![-1.0, -1.0, 1.0, -1.0, -1.0, 1.0, 1.0, 1.0], 0)], &[0, 1, 2, 2, 1, 3]);
    if !name.is_empty() {
        c.image(p, name, 0, &photo_image(), CLAMP);
    }
    set(c, p);
    Ok(Box::new(move |c| {
        c.picture([0.0; 3]);
        c.draw(v);
    }))
}

/// A square over the whole picture for the shaders with a mesh's vertex
/// shader.
fn screen(c: &Cx, p: u32) -> Vao {
    c.place(p, MVP, M4::ID, M4::ID);
    c.mesh(p, &Mesh::quad(), SHORT)
}

/* ---- one function per effect -------------------------------------------- */

/// Cards on a helix that all face the camera; the colour is the card's own
/// coordinates and where it stands.
fn bill(c: &Cx) -> Result<Frame, String> {
    let p = c.program()?;
    let (mut q, mut at, mut idx) = (vec![], vec![], vec![]);
    for k in 0..28u16 {
        let a = f64::from(k) * 0.6;
        let m = [0.45 * sin(a), -0.75 + 1.5 * f64::from(k) / 27.0, 0.45 * cos(a)];
        for d in [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0], [1.0, 1.0f32]] {
            q.extend(d);
            at.extend(f3(&[m]));
        }
        idx.extend([0, 1, 2, 2, 1, 3].map(|i| 4 * k + i));
    }
    let v = c.vao(p, &[("a_q", 2, q, 0), ("a_c", 3, at, 0)], &idx);
    c.m4(p, "view", &[M4::view([1.6, 1.0, 2.4], [0.0; 3])]);
    c.m4(p, "proj", &[M4::lens(38.0, 0.1, 20.0)]);
    c.set(p, "s", 1, &[0.3]);
    Ok(Box::new(move |c| {
        c.picture(DARK);
        c.draw(v);
    }))
}

/// The photograph smeared along a slant by nine taps.
fn blur(c: &Cx) -> Result<Frame, String> {
    let p = c.program()?;
    let v = screen(c, p);
    c.image(p, "tex", 0, &photo_image(), CLAMP);
    c.set(p, "dir", 2, &[3.5 / 512.0, 1.5 / 512.0]);
    c.set(p, "w", 1, &[0.2, 0.16, 0.12, 0.08, 0.04]);
    Ok(Box::new(move |c| {
        c.picture([0.0; 3]);
        c.draw(v);
    }))
}

/// The photograph in four levels a channel, dithered by a 4x4 matrix.
fn dither(c: &Cx) -> Result<Frame, String> {
    filter(c, "u_tex", |c, p| {
        c.set(p, "u_levels", 1, &[3.0]);
        let m = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5].map(|k: i32| (k as f32 + 0.5) / 16.0);
        c.set(p, "u_matrix", 1, &m);
    })
}

/// A chrome ring and ball that mirror the sky over a chequered paint.
fn envmap(c: &Cx) -> Result<Frame, String> {
    let p = c.program()?;
    let v = c.mesh(p, &ornament().tiled(8.0, 4.0), LONG);
    let eye = [0.0, 0.9, 3.6];
    c.place(p, VIEW_PROJ, camera(eye, [0.0; 3], 40.0), M4::turn(UP, 0.3));
    c.sky(p, "u_env", 0);
    c.image(p, "u_albedo", 1, &Image::rgb(64, chequer(2.0, [0.9, 0.2, 0.15], [0.95; 3])), REPEAT);
    c.set3(p, "u_eye", eye);
    c.set(p, "u_reflectivity", 1, &[0.75]);
    Ok(Box::new(move |c| {
        c.picture(DARK);
        c.draw(v);
    }))
}

/// Two rows of brick pillars that fade into the fog.
fn fog(c: &Cx) -> Result<Frame, String> {
    let p = c.program()?;
    let mut parts = vec![Mesh::floor(20.0).tiled(20.0, 20.0)];
    for k in 0..9 {
        for x in [-1.6, 1.6] {
            parts.push(Mesh::cube([0.35, 1.2, 0.35]).tiled(0.75, 1.5).at(M4::shift([
                x,
                1.2,
                3.0 - 2.4 * f64::from(k),
            ])));
        }
    }
    let v = c.mesh(p, &Mesh::all(&parts), LONG);
    let eye = [0.5, 1.5, 7.0];
    c.place(p, VIEW_PROJ, camera(eye, [0.0, 1.0, 0.0], 45.0), M4::ID);
    c.image(p, "u_albedo", 0, &Image::rgb(256, brick_colour), REPEAT);
    c.set3(p, "u_eye", eye);
    c.set3(p, "u_fogColor", [0.72, 0.78, 0.84]);
    c.set3(p, "u_fogRange", [4.0, 20.0, 0.09]);
    c.int(p, "u_fogMode", 2);
    Ok(Box::new(move |c| {
        c.picture([0.72, 0.78, 0.84]);
        c.draw(v);
    }))
}

/// The photograph blurred evenly: along x into a texture, then along y.
fn gauss(c: &Cx) -> Result<Frame, String> {
    let p = c.program()?;
    let v = c.vao(p, &[("a_pos", 2, vec![-1.0, -1.0, 1.0, -1.0, -1.0, 1.0, 1.0, 1.0], 0)], &[0, 1, 2, 2, 1, 3]);
    c.set(p, "u_sigma", 1, &[2.8]);
    let (fbo, half) = c.target(p, "u_tex", 1, SIZE, true, LINEAR);
    c.image(p, "u_tex", 0, &photo_image(), CLAMP);
    Ok(Box::new(move |c| {
        c.bind(1, 0);
        c.pass(fbo, SIZE, [0.0, 0.0, 0.0, 1.0]);
        c.int(p, "u_tex", 0);
        c.set(p, "u_step", 2, &[1.5 / 512.0, 0.0]);
        c.draw(v);
        c.bind(1, half);
        c.picture([0.0; 3]);
        c.int(p, "u_tex", 1);
        c.set(p, "u_step", 2, &[0.0, 1.5 / 512.0]);
        c.draw(v);
    }))
}

/// Glass: the sky bent through a ring and a ball, mirrored at the rims.
fn glass(c: &Cx) -> Result<Frame, String> {
    let p = c.program()?;
    let v = c.mesh(p, &ornament(), LONG);
    let eye = [0.0, 0.9, 3.6];
    c.m4(p, "u_viewProj", &[camera(eye, [0.0; 3], 40.0)]);
    c.m4(p, "u_model", &[M4::turn(UP, 0.3)]);
    c.set3(p, "u_eye", eye);
    c.set(p, "u_eta", 1, &[0.66]);
    c.sky(p, "u_env", 0);
    c.set3(p, "u_tint", [0.75, 0.95, 0.85]);
    Ok(Box::new(move |c| {
        c.picture(DARK);
        c.draw(v);
    }))
}

/// The photograph graded: warm lights, teal shadows, more colour.
fn grade(c: &Cx) -> Result<Frame, String> {
    filter(c, "u_tex", |c, p| {
        c.set3(p, "u_lift", [0.0, 0.05, 0.1]);
        c.set3(p, "u_gamma", [1.1, 1.0, 0.9]);
        c.set3(p, "u_gain", [1.2, 1.02, 0.85]);
        c.set(p, "u_saturation", 1, &[1.35]);
        c.m3(p, "u_mix", &[0.9, 0.05, 0.05, 0.08, 0.9, 0.05, 0.02, 0.05, 0.9]);
    })
}

/// The photograph with its hues turned by a third of the circle: red
/// balloon green, green one blue, blue sky red.
fn hsv(c: &Cx) -> Result<Frame, String> {
    let p = c.program()?;
    let v = screen(c, p);
    c.image(p, "tex", 0, &photo_image(), CLAMP);
    c.set(p, "shift", 3, &[2.0, 1.1, 1.0]);
    Ok(Box::new(move |c| {
        c.picture([0.0; 3]);
        c.draw(v);
    }))
}

/// 125 boxes in one instanced draw, each with its own matrix and spin.
fn inst(c: &Cx) -> Result<Frame, String> {
    let p = c.program()?;
    let m = Mesh::cube([1.0; 3]);
    let (mut at, mut id) = (vec![], vec![]);
    for k in 0..125 {
        let g = [k % 5, k / 5 % 5, k / 25].map(|v| f64::from(v) * 0.36 - 0.5);
        at.extend((M4::shift(g) * M4::turn(norm([1.0, 0.0, 1.0]), 0.4) * M4::scale([0.1; 3])).flat());
        id.push(k as f32);
    }
    let uv = m.uv.iter().flatten().map(|&v| v as f32).collect();
    let attrs = [
        ("a_pos", 3, f3(&m.pos), 0),
        ("a_n", 3, f3(&m.n), 0),
        ("a_uv", 2, uv, 0),
        ("a_m", 16, at, 1),
        ("a_id", 1, id, 1),
    ];
    let v = c.vao(p, &attrs, &m.idx);
    c.m4(p, "vp", &[camera([2.6, 2.1, 3.4], [0.22, 0.2, 0.22], 32.0)]);
    c.set(p, "t", 1, &[0.8]);
    Ok(Box::new(move |c| {
        c.picture(DARK);
        c.draw_as(TRIANGLES, v, 125);
    }))
}

/// The photograph embossed by a 3x3 kernel.
fn kernel(c: &Cx) -> Result<Frame, String> {
    filter(c, "u_tex", |c, p| {
        c.set(p, "u_texel", 2, &[1.0 / 512.0; 2]);
        c.m3(p, "u_kernel", &[-2.0, -1.0, 0.0, -1.0, 1.0, 1.0, 0.0, 1.0, 2.0]);
        c.set(p, "u_bias", 1, &[0.0]);
    })
}

/// The photograph through a 16x16x16 table that makes it an old print:
/// brown shadows, cream lights, a little of its own colour left.
fn lut(c: &Cx) -> Result<Frame, String> {
    filter(c, "u_tex", |c, p| {
        let mut t = vec![];
        for g in 0..16 {
            for x in 0..256 {
                let rgb = [x % 16, g, x / 16].map(|v| f64::from(v) / 15.0);
                let l = smooth(-0.1, 1.05, dot(rgb, [0.3, 0.59, 0.11]));
                let print = mix([0.16, 0.07, 0.03], [1.0, 0.94, 0.78], l);
                let o = mix(print, rgb, 0.2);
                t.extend([byte(o[0]), byte(o[1]), byte(o[2]), 255]);
            }
        }
        c.plain(p, "u_lut", 1, [256, 16], RGBA, &t);
    })
}

fn mandel(c: &Cx) -> Result<Frame, String> {
    filter(c, "", |c, p| {
        c.set(p, "u_center", 2, &[-0.65, 0.0]);
        c.set(p, "u_zoom", 1, &[2.7]);
        c.set(p, "u_phase", 3, &[3.4, 2.6, 1.6]);
    })
}

/// A ball on a floor beside a pillar, found by marching along each ray.
fn march(c: &Cx) -> Result<Frame, String> {
    let p = c.program()?;
    let v = screen(c, p);
    c.set(p, "time", 1, &[0.5]);
    c.set(p, "size", 2, &[512.0; 2]);
    Ok(Box::new(move |c| {
        c.picture([0.0; 3]);
        c.draw(v);
    }))
}

/// A ball on its way to a cushion and a spiked fruit at once.
fn morph(c: &Cx) -> Result<Frame, String> {
    let p = c.program()?;
    let cushion = |u: f64, v: f64| {
        let d = ball(u, v);
        let q = d.map(|x| x * x * x * x);
        mul(d, 1.1 / (q[0] + q[1] + q[2]).sqrt().sqrt())
    };
    let fruit = |u: f64, v: f64| {
        mul(
            ball(u, v),
            1.0 + 0.45 * sin(2.0 * PI * 6.0 * u) * sin(PI * 6.0 * v) * smooth(0.0, 0.3, v * (1.0 - v) * 2.0),
        )
    };
    let (a, b, d) = (Mesh::surface(96, 64, ball), Mesh::surface(96, 64, cushion), Mesh::surface(96, 64, fruit));
    let attrs = [
        ("a_pos", 3, f3(&a.pos), 0),
        ("a_normal", 3, f3(&a.n), 0),
        ("a_pos1", 3, f3(&b.pos), 0),
        ("a_normal1", 3, f3(&b.n), 0),
        ("a_pos2", 3, f3(&d.pos), 0),
        ("a_normal2", 3, f3(&d.n), 0),
    ];
    let v = c.vao(p, &attrs, &a.idx);
    c.set(p, "u_weights", 1, &[0.35, 0.5]);
    c.m4(p, "u_mvp", &[camera([0.0, 1.5, 4.2], [0.0; 3], 38.0)]);
    c.m3(p, "u_normalMat", &M4::ID.flat3());
    c.set3(p, "u_sky", [0.95, 0.9, 0.7]);
    c.set3(p, "u_ground", [0.1, 0.05, 0.25]);
    Ok(Box::new(move |c| {
        c.picture(DARK);
        c.draw(v);
    }))
}

/// Chrome with round studs from a normal map. Large in its own units and
/// closely tiled: the shader multiplies differences of the position by
/// differences of the coordinates between two pixels, and squares that,
/// which at mediump (16 bits) is 0 for an object of size 1.
fn nmap(c: &Cx) -> Result<Frame, String> {
    let p = c.program()?;
    let m = Mesh::all(&[
        Mesh::torus(3.8, 1.2).tiled(24.0, 8.0).at(M4::turn(norm([1.0, 0.0, 0.35]), 0.9)),
        Mesh::sphere(2.2).tiled(16.0, 8.0),
    ]);
    let v = c.mesh(p, &m, SHORT);
    let eye = [0.0, 3.6, 14.4];
    c.place(p, MVP, camera(eye, [0.0; 3], 40.0), M4::ID);
    c.image(p, "bumps", 0, &Image::bumps(128, 1.0, studs(1.0)), REPEAT);
    c.sky(p, "sky", 1);
    c.set3(p, "eye", eye);
    Ok(Box::new(move |c| {
        c.picture(DARK);
        c.draw(v);
    }))
}

fn noise(c: &Cx) -> Result<Frame, String> {
    let p = c.program()?;
    let v = screen(c, p);
    c.set(p, "time", 1, &[1.5]);
    Ok(Box::new(move |c| {
        c.picture([0.0; 3]);
        c.draw(v);
    }))
}

/// Domes and rings seen from above, dark where the ground around them is
/// closed in. The shader samples the heights at its own position.
fn openness(c: &Cx) -> Result<Frame, String> {
    let p = c.program()?;
    let m = Mesh::surface(128, 128, |u, v| [2.0 * u - 1.0, 2.0 * v - 1.0, tray(2.0 * u, 2.0 * v)]);
    let pos = m.pos.iter().flat_map(|q| [q[0] as f32, q[1] as f32, q[2] as f32, 1.0]).collect();
    let v = c.vao(p, &[("p", 4, pos, 0), ("n", 3, f3(&m.n), 0)], &m.idx);
    c.image(p, "u_height", 0, &Image::rgb(256, |u, v| [tray(u, v); 3]), REPEAT);
    let probes: Vec<V3> = (0..6)
        .map(|k| {
            let a = f64::from(k) * PI / 3.0;
            let r = if k % 2 == 0 { 0.85 } else { 0.5 };
            [r * cos(a), r * sin(a), 0.6]
        })
        .collect();
    c.set(p, "u_offsets", 3, &f3(&probes));
    c.set(p, "u_reach", 1, &[0.22]);
    Ok(Box::new(move |c| {
        c.picture([0.0; 3]);
        c.draw(v);
    }))
}

/// A flat square of bricks that looks deep because its texture is looked up
/// along the slanted view.
fn parallax(c: &Cx) -> Result<Frame, String> {
    let p = c.program()?;
    let m = Mesh::quad();
    let uv = m.uv.iter().flatten().map(|&v| v as f32).collect();
    let tan = m.pos.iter().flat_map(|_| [1.0, 0.0, 0.0, 1.0f32]).collect();
    let attrs =
        [("a_pos", 3, f3(&m.pos), 0), ("a_normal", 3, f3(&m.n), 0), ("a_tangent", 4, tan, 0), ("a_uv", 2, uv, 0)];
    let v = c.vao(p, &attrs, &m.idx);
    let eye = [0.9, -1.9, 1.9];
    c.m4(p, "u_mvp", &[camera(eye, [0.0, -0.05, 0.0], 42.0)]);
    c.set3(p, "u_eye", eye);
    c.image(p, "u_height", 0, &Image::rgb(256, |u, v| [brick_height(u, v); 3]), REPEAT);
    c.image(p, "u_albedo", 1, &Image::rgb(256, brick_colour), REPEAT);
    c.set(p, "u_scale", 1, &[0.07]);
    Ok(Box::new(move |c| {
        c.picture(DARK);
        c.draw(v);
    }))
}

/// A fountain of 600 sparks, point sprites added together.
fn particles(c: &Cx) -> Result<Frame, String> {
    let p = c.program()?;
    let (mut from, mut speed, mut life) = (vec![], vec![], vec![]);
    for k in 0..600 {
        let r = |s| cell(k, 0, s);
        let (a, out) = (2.0 * PI * r(1), 0.3 + 0.8 * r(2));
        from.push([0.05 * cos(a), -1.0, 0.05 * sin(a)]);
        speed.push([out * cos(a), 2.6 + 0.9 * r(3), out * sin(a)]);
        life.extend([2.0 * r(4) as f32, 1.6 + 0.5 * r(5) as f32]);
    }
    let v = c.vao(p, &[("a_origin", 3, f3(&from), 0), ("a_velocity", 3, f3(&speed), 0), ("a_life", 2, life, 0)], &[]);
    c.m4(p, "u_viewProj", &[camera([0.0, 0.3, 4.2], [0.0; 3], 45.0)]);
    c.set3(p, "u_gravity", [0.0, -3.2, 0.0]);
    c.set(p, "u_time", 1, &[7.0]);
    c.set(p, "u_pointScale", 1, &[130.0]);
    c.image(p, "u_sprite", 0, &Image::new(32, |u, v| [1.0, 1.0, 1.0, puff(u, v)]), CLAMP);
    c.set(p, "u_from", 4, &[1.0, 0.7, 0.3, 0.45]);
    c.set(p, "u_to", 4, &[0.9, 0.15, 0.25, 0.3]);
    Ok(Box::new(move |c| {
        c.picture([0.02, 0.02, 0.06]);
        c.blend(ONE, ONE);
        c.draw_as(POINTS, v, 1);
    }))
}

/// Sixteen balls: rougher to the right, more metal upwards.
fn pbr(c: &Cx) -> Result<Frame, String> {
    let p = c.program()?;
    let v = c.mesh(p, &Mesh::sphere(0.42), SHORT);
    let eye = [0.0, 0.0, 8.0];
    let vp = camera(eye, [0.0; 3], 28.0);
    c.set3(p, "eye", eye);
    c.set(p, "at", 3, &f3(&[[-4.0, 4.0, 5.0], [4.0, 4.0, 5.0], [-4.0, -3.0, 5.0], [3.0, -4.0, 6.0]]));
    c.set(p, "power", 3, &f3(&[[75.0, 72.0, 66.0], [28.0, 30.0, 36.0], [8.0, 10.0, 16.0], [12.0, 8.0, 6.0]]));
    c.set3(p, "base", [1.0, 0.3, 0.06]);
    Ok(Box::new(move |c| {
        c.picture(DARK);
        for k in 0..16 {
            let (x, y) = (f64::from(k % 4), f64::from(k / 4));
            let m = M4::shift([x - 1.5, y - 1.5, 0.0]);
            c.place(p, MVP, vp * m, m);
            c.set(p, "metal", 1, &[(y / 3.0) as f32]);
            /* from 0.3: below it the lobe's square underflows at mediump */
            c.set(p, "rough", 1, &[(0.3 + 0.2 * x) as f32]);
            c.draw(v);
        }
    }))
}

/// The depth of a pass, in the three colour channels the scene's shader
/// puts together again.
pub(super) const PACK_VS: &str =
    "attribute vec3 a_pos;\nuniform mat4 u_light;\nvoid main() { gl_Position = u_light * vec4(a_pos, 1.0); }\n";
const PACK_FS: &str = "precision highp float;
void main() {
    float d = gl_FragCoord.z * 255.0;
    float hi = floor(d);
    float mid = floor((d - hi) * 256.0);
    gl_FragColor = vec4(hi / 255.0, mid / 255.0, 0.0, 1.0);
}
";
pub(super) const FLAT_FS: &str = "precision mediump float;\nvoid main() { gl_FragColor = vec4(1.0); }\n";

/// The courtyard with soft-edged shadows, from a map with the depth packed
/// in its colours.
fn pcf(c: &Cx) -> Result<Frame, String> {
    let (light, dir) = yard_light();
    let m = courtyard();
    let q = c.program_of(PACK_VS, PACK_FS)?;
    let shade = c.mesh(q, &m, LONG);
    c.m4(q, "u_light", &[light]);
    let p = c.program()?;
    let v = c.mesh(p, &m, LONG);
    c.m4(p, "u_viewProj", &[camera(YARD_EYE, YARD_AT, 40.0)]);
    c.m4(p, "u_model", &[M4::ID]);
    c.m4(p, "u_lightMat", &[light]);
    let (fbo, map) = c.target(p, "u_shadowMap", 0, SIZE, true, NEAREST);
    c.set(p, "u_texel", 2, &[1.0 / 512.0; 2]);
    c.set3(p, "u_lightDir", dir);
    c.set(p, "u_color", 4, &[0.95, 0.8, 0.55, 1.0]);
    Ok(Box::new(move |c| {
        c.bind(0, 0);
        c.pass(fbo, SIZE, [1.0; 4]);
        c.using(q);
        c.draw(shade);
        c.bind(0, map);
        c.picture(DARK);
        c.using(p);
        c.draw(v);
    }))
}

/// Blue enamel under a white, a red and a green lamp.
fn phong(c: &Cx) -> Result<Frame, String> {
    let p = c.program()?;
    let v = c.mesh(p, &ornament(), LONG);
    let eye = [0.0, 0.9, 3.6];
    c.place(p, VIEW_PROJ, camera(eye, [0.0; 3], 40.0), M4::turn(UP, 0.3));
    c.set3(p, "u_material.ambient", [0.03, 0.04, 0.08]);
    c.set3(p, "u_material.diffuse", [0.35, 0.45, 0.85]);
    c.set3(p, "u_material.specular", [0.8; 3]);
    c.set(p, "u_material.shininess", 1, &[40.0]);
    let lamps = [
        ([1.5, 2.5, 2.5], [1.8, 1.8, 1.7]),
        ([-2.5, 0.5, 1.5], [2.2, 0.4, 0.3]),
        ([1.0, -2.2, 1.5], [0.3, 1.8, 0.5]),
        ([0.0, 0.0, 9.0], [9.0, 0.0, 9.0]), /* past u_count: must not light anything */
    ];
    for (i, (at, tint)) in lamps.into_iter().enumerate() {
        c.set3(p, &format!("u_lights[{i}].position"), at);
        c.set3(p, &format!("u_lights[{i}].color"), tint);
        c.set3(p, &format!("u_lights[{i}].attenuation"), [0.6, 0.1, 0.05]);
    }
    c.int(p, "u_count", 3);
    c.set3(p, "u_eye", eye);
    Ok(Box::new(move |c| {
        c.picture(DARK);
        c.draw(v);
    }))
}

/// A user interface's panel: four different corners, a border, blended.
fn roundrect(c: &Cx) -> Result<Frame, String> {
    let p = c.program()?;
    let v = c.vao(p, &[("a_pos", 2, vec![-1.0, -1.0, 1.0, -1.0, -1.0, 1.0, 1.0, 1.0], 0)], &[0, 1, 2, 2, 1, 3]);
    c.set(p, "u_half", 2, &[256.0; 2]);
    c.set(p, "u_size", 2, &[210.0, 140.0]);
    c.set(p, "u_radii", 4, &[8.0, 40.0, 80.0, 130.0]);
    c.set(p, "u_fill", 4, &[0.15, 0.45, 0.85, 0.8]);
    c.set(p, "u_border", 4, &[1.0, 0.85, 0.3, 1.0]);
    c.set(p, "u_width", 1, &[12.0]);
    Ok(Box::new(move |c| {
        c.picture([0.9, 0.9, 0.86]);
        c.blend(ONE, ONE_MINUS_SRC_ALPHA);
        c.draw(v);
    }))
}

/// Three lines of text from a distance field, with an outline and a
/// shadow.
fn sdftext(c: &Cx) -> Result<Frame, String> {
    const GLYPHS: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789-./_:";
    const CELL: usize = 48;
    const ATLAS: usize = 512;
    let p = c.program()?;
    /* ten cells a row; a glyph's unit is 6 texels, its origin 12 in */
    let mut a = vec![0u8; ATLAS * ATLAS];
    for (k, g) in GLYPHS.chars().enumerate() {
        let one = g.to_string();
        for y in 0..CELL {
            for x in 0..CELL {
                let d = text_distance(&one, (x as f64 - 11.5) / 6.0, (y as f64 - 5.5) / 6.0);
                a[(k / 10 * CELL + y) * ATLAS + k % 10 * CELL + x] = byte(0.5 + (0.55 - d) * 0.6);
            }
        }
    }
    let (mut rect, mut idx) = (vec![], vec![]);
    for (text, x0, y0, s) in [
        ("YAKOGL", 34.0, 330.0, 1.9),
        ("MALI-G31", 30.0, 215.0, 1.45),
        ("SIGNED DISTANCE", 38.0, 130.0, 0.75),
        ("0123456789", 42.0, 45.0, 1.1f32),
    ] {
        for (i, g) in text.chars().enumerate() {
            let Some(k) = GLYPHS.find(g) else { continue };
            let n = (rect.len() / 4) as u16;
            let (u, v) = ((k % 10 * CELL) as f32, (k / 10 * CELL) as f32);
            let x = x0 + i as f32 * 38.0 * s - 12.0 * s;
            for (dx, dy) in [(0.0, 0.0), (48.0, 0.0), (0.0, 48.0), (48.0, 48.0)] {
                rect.extend([x + dx * s, y0 + dy * s, u + dx, v + dy]);
            }
            idx.extend([0, 1, 2, 2, 1, 3].map(|k| n + k));
        }
    }
    let v = c.vao(p, &[("a_rect", 4, rect, 0)], &idx);
    c.m4(p, "u_mvp", &[M4::shift([-1.0, -1.0, 0.0]) * M4::scale([2.0 / 512.0, 2.0 / 512.0, 1.0])]);
    c.set(p, "u_atlas", 2, &[ATLAS as f32; 2]);
    c.plain(p, "u_glyphs", 0, [ATLAS; 2], ALPHA, &a);
    c.set(p, "u_fill", 4, &[1.0, 0.95, 0.85, 1.0]);
    c.set(p, "u_outline", 4, &[0.75, 0.15, 0.1, 1.0]);
    c.set(p, "u_edge", 2, &[0.13, 0.04]);
    c.set(p, "u_shadowOffset", 2, &[3.0 / 512.0, -3.0 / 512.0]);
    Ok(Box::new(move |c| {
        c.picture([0.45, 0.6, 0.7]);
        c.blend(SRC_ALPHA, ONE_MINUS_SRC_ALPHA);
        c.draw(v);
    }))
}

/// The courtyard, white where the light reaches and black where a depth
/// texture says it does not.
fn shadow(c: &Cx) -> Result<Frame, String> {
    let (light, _) = yard_light();
    let m = courtyard();
    let q = c.program_of(PACK_VS, FLAT_FS)?;
    let shade = c.mesh(q, &m, SHORT);
    c.m4(q, "u_light", &[light]);
    let p = c.program()?;
    let v = c.mesh(p, &m, SHORT);
    c.place(p, MVP, camera(YARD_EYE, YARD_AT, 40.0), M4::ID);
    c.m4(p, "lvp", &[light]);
    let (fbo, map) = c.target(p, "sm", 0, 1024, false, NEAREST);
    c.set(p, "texel", 2, &[1.0 / 1024.0; 2]);
    Ok(Box::new(move |c| {
        c.bind(0, 0);
        c.pass(fbo, 1024, [1.0; 4]);
        c.using(q);
        c.draw(shade);
        c.bind(0, map);
        c.picture([0.25, 0.4, 0.6]);
        c.using(p);
        c.draw(v);
    }))
}

/// A tube curled by a chain of 24 bones, four a vertex.
fn skin(c: &Cx) -> Result<Frame, String> {
    let p = c.program()?;
    let m = Mesh::surface(32, 96, |u, v| {
        let r = 0.13 * (1.0 - 0.6 * v) + 0.02 * smooth(0.02, 0.0, v);
        [r * sin(2.0 * PI * u), v * 2.4, r * cos(2.0 * PI * u)]
    });
    const LINK: f64 = 0.1;
    let (mut joint, mut weight) = (vec![], vec![]);
    for q in &m.pos {
        let at = (q[1] / LINK - 0.5).clamp(0.0, 23.0);
        let first = (at.floor() - 1.0).clamp(0.0, 20.0);
        let w = [0.0, 1.0, 2.0, 3.0].map(|k| {
            let d = (at - first - k) / 2.0;
            (1.0 - d * d).max(0.0) * (1.0 - d * d).max(0.0)
        });
        let sum: f64 = w.iter().sum();
        for (k, w) in w.into_iter().enumerate() {
            joint.push((first + k as f64) as f32);
            weight.push((w / sum) as f32);
        }
    }
    let mut bones = vec![];
    let mut chain = M4::shift([0.1, -0.45, 0.0]);
    for k in 0..24 {
        let bend = 0.05 + 0.011 * f64::from(k);
        chain = chain * M4::turn([0.0, 0.0, 1.0], bend) * M4::turn([1.0, 0.0, 0.0], 0.03);
        /* the bone starts at k links up the unbent tube */
        bones.push(chain * M4::shift([0.0, -f64::from(k) * LINK, 0.0]));
        chain = chain * M4::shift([0.0, LINK, 0.0]);
    }
    let uv = m.uv.iter().flatten().map(|&v| v as f32).collect();
    let attrs = [
        ("a_pos", 3, f3(&m.pos), 0),
        ("a_n", 3, f3(&m.n), 0),
        ("a_uv", 2, uv, 0),
        ("a_j", 4, joint, 0),
        ("a_w", 4, weight, 0),
    ];
    let v = c.vao(p, &attrs, &m.idx);
    c.m4(p, "bones", &bones);
    c.m4(p, "vp", &[camera([0.0, 0.4, 3.0], [-0.3, 0.1, 0.0], 38.0)]);
    Ok(Box::new(move |c| {
        c.picture(DARK);
        c.draw(v);
    }))
}

/// The sky from inside its cube.
fn skybox(c: &Cx) -> Result<Frame, String> {
    let p = c.program()?;
    let m = Mesh::cube([1.0; 3]);
    let v = c.vao(p, &[("a_pos", 3, f3(&m.pos), 0)], &m.idx);
    c.m4(p, "u_view", &[M4::view([3.0, 1.0, 2.0], [4.0, 1.25, 3.6])]);
    c.m4(p, "u_proj", &[M4::lens(75.0, 0.1, 10.0)]);
    c.sky(p, "u_sky", 0);
    c.set3(p, "u_horizon", [0.95, 0.75, 0.6]);
    Ok(Box::new(move |c| {
        c.picture([1.0, 0.0, 1.0]);
        c.draw(v);
    }))
}

/// The photograph's edges.
fn sobel(c: &Cx) -> Result<Frame, String> {
    filter(c, "u_tex", |c, p| {
        c.set(p, "u_texel", 2, &[1.0 / 512.0; 2]);
        c.set(p, "u_threshold", 1, &[0.35]);
    })
}

/// A grating on a dark stage, its holes cut out by the texture's alpha,
/// under a warm and a blue spotlight.
fn spot(c: &Cx) -> Result<Frame, String> {
    let p = c.program()?;
    let m = Mesh::all(&[
        Mesh::floor(3.0).tiled(6.0, 6.0),
        Mesh::sphere(0.7).tiled(8.0, 4.0).at(M4::shift([0.0, 0.9, 0.0])),
    ]);
    let v = c.mesh(p, &m, SHORT);
    c.place(p, MVP, camera([0.0, 4.0, 5.2], [0.0, 0.3, 0.0], 45.0), M4::ID);
    let lamps =
        [([-2.0, 4.0, 1.5], [-0.8, 0.0, 0.2], [2.6, 1.9, 1.0]), ([2.2, 3.6, 1.0], [0.9, 0.2, -0.2], [0.6, 1.1, 2.8])];
    for (i, (from, to, tint)) in lamps.into_iter().enumerate() {
        c.set3(p, &format!("L[{i}].pos"), from);
        c.set3(p, &format!("L[{i}].dir"), norm(sub(to, from)));
        c.set3(p, &format!("L[{i}].col"), tint);
        c.set(p, &format!("L[{i}].cut"), 1, &[0.95]);
        c.set(p, &format!("L[{i}].outer"), 1, &[0.91]);
    }
    let grate = Image::new(64, |u, v| {
        let edge = u.min(1.0 - u).min(v.min(1.0 - v));
        let c = 0.75 + 0.25 * clouds(u, v, 8, 70);
        [c, c * 0.95, c * 0.9, if edge < 0.2 { 1.0 } else { 0.0 }]
    });
    c.image(p, "tex", 0, &grate, REPEAT);
    Ok(Box::new(move |c| {
        c.picture([0.02, 0.02, 0.03]);
        c.draw(v);
    }))
}

/// Balls and a box in a room's corner, dark where they touch: the positions
/// and normals the shader reads are found here by following each pixel's
/// ray.
fn ssao(c: &Cx) -> Result<Frame, String> {
    const N: usize = 256;
    let p = c.program()?;
    let v = screen(c, p);
    let lens = M4::lens(45.0, 0.1, 40.0);
    let world = M4::view([1.2, 1.7, 4.4], [0.0, 0.45, 0.0]);
    /* back to the world: the view's turn is its own transpose */
    let back = |d: V3| [0, 1, 2].map(|i| dot([world.0[i][0], world.0[i][1], world.0[i][2]], d));
    let eye = [1.2, 1.7, 4.4];
    let balls = [([-0.75, 0.55, 0.3], 0.55), ([0.25, 0.35, 0.9], 0.35), ([1.35, 0.3, 0.6], 0.3)];
    let (lo, hi) = ([0.3, 0.0, -0.9], [1.3, 1.1, 0.0]);
    let (mut place, mut face) = (vec![], vec![]);
    for y in 0..N {
        for x in 0..N {
            let s = [x, y].map(|k| (2.0 * (k as f64 + 0.5) / N as f64 - 1.0) / lens.0[0][0]);
            let d = back([s[0], s[1], -1.0]);
            let (mut t, mut n) = (30.0, [0.0, 0.0, 1.0]);
            let mut hit = |at: f64, normal: V3| {
                if at > 0.0 && at < t {
                    t = at;
                    n = normal;
                }
            };
            hit(-eye[1] / d[1], [0.0, 1.0, 0.0]);
            hit((-1.2 - eye[2]) / d[2], [0.0, 0.0, 1.0]);
            hit((-1.7 - eye[0]) / d[0], [1.0, 0.0, 0.0]);
            for (m, r) in balls {
                let o = sub(eye, m);
                let (a, b) = (dot(d, d), dot(o, d));
                let q = b * b - a * (dot(o, o) - r * r);
                if q > 0.0 {
                    let at = (-b - q.sqrt()) / a;
                    hit(at, norm(sub(add(eye, mul(d, at)), m)));
                }
            }
            let (mut near, mut far, mut side) = (0.0, 1e9, 0);
            for i in 0..3 {
                let (a, b) = ((lo[i] - eye[i]) / d[i], (hi[i] - eye[i]) / d[i]);
                if a.min(b) > near {
                    near = a.min(b);
                    side = i;
                }
                far = a.max(b).min(far);
            }
            if near < far {
                let mut m = [0.0; 3];
                m[side] = if d[side] > 0.0 { -1.0 } else { 1.0 };
                hit(near, m);
            }
            let q = world.point(add(eye, mul(d, t)));
            place.extend([q[0] as f32, q[1] as f32, q[2] as f32, 1.0]);
            let m = world.dir(n);
            face.extend([m[0] as f32, m[1] as f32, m[2] as f32, 0.0]);
        }
    }
    c.floats(p, "where", 0, N, RGBA32F, &place);
    c.floats(p, "facing", 1, N, RGBA32F, &face);
    let probes: Vec<V3> = (0..12)
        .map(|k| {
            let (a, z) = (f64::from(k) * 2.4, 0.15 + 0.8 * f64::from(k) / 12.0);
            let r = (1.0 - z * z).sqrt();
            mul([r * cos(a), r * sin(a), z], 0.35 + 0.65 * cell(k.into(), 1, 80))
        })
        .collect();
    c.set(p, "probe", 3, &f3(&probes));
    c.m4(p, "lens", &[lens]);
    c.set(p, "reach", 1, &[0.45]);
    Ok(Box::new(move |c| {
        c.picture([0.0; 3]);
        c.draw(v);
    }))
}

/// An island: sand at the water's edge, grass, rock on the steep parts,
/// snow on the peak.
fn terrain(c: &Cx) -> Result<Frame, String> {
    let p = c.program()?;
    let v = c.mesh(p, &Mesh::surface(120, 120, |u, v| [6.0 * u - 3.0, 2.6 * land(u, v), 3.0 - 6.0 * v]), LONG);
    c.place(p, VIEW_PROJ, camera([1.0, 4.6, 6.8], [0.0, 0.5, 0.2], 42.0), M4::ID);
    let splat = Image::new(256, |u, v| {
        let h = land(u, v);
        let e = 0.004;
        let (dx, dy) = ((land(u + e, v) - land(u - e, v)) / (2.0 * e), (land(u, v + e) - land(u, v - e)) / (2.0 * e));
        let steep = smooth(1.2, 2.2, (dx * dx + dy * dy).sqrt());
        let snow = smooth(0.62, 0.7, h);
        let sand = smooth(0.16, 0.1, h);
        let rock = steep * (1.0 - snow) * (1.0 - sand);
        [(1.0 - snow - sand - rock).max(0.0), rock, sand, snow]
    });
    c.image(p, "u_splat", 0, &splat, CLAMP);
    let ground = |a: V3, b: V3, n: i64, s: u32| Image::rgb(128, move |u, v| mix(a, b, clouds(u, v, n, s)));
    c.image(p, "u_grass", 1, &ground([0.1, 0.3, 0.05], [0.45, 0.65, 0.2], 16, 90), REPEAT);
    c.image(p, "u_rock", 2, &ground([0.2, 0.18, 0.17], [0.7, 0.64, 0.58], 6, 95), REPEAT);
    c.image(p, "u_sand", 3, &ground([0.75, 0.62, 0.4], [1.0, 0.92, 0.7], 32, 100), REPEAT);
    c.image(p, "u_snow", 4, &ground([0.85, 0.9, 1.0], [1.0; 3], 8, 105), REPEAT);
    c.set(p, "u_tiling", 4, &[1.0, 0.8, 1.5, 0.7]);
    c.set3(p, "u_sun", norm([-0.7, 0.6, 0.4]));
    Ok(Box::new(move |c| {
        c.picture([0.45, 0.65, 0.85]);
        c.draw(v);
    }))
}

/// The photograph as light, its sun forty times white, through the three
/// tone curves, one above the other.
fn tone(c: &Cx) -> Result<Frame, String> {
    const N: usize = 256;
    let p = c.program()?;
    let v = c.mesh(p, &Mesh::quad(), SHORT);
    let mut light = vec![];
    for y in 0..N {
        for x in 0..N {
            let (u, w) = ((x as f64 + 0.5) / N as f64, (y as f64 + 0.5) / N as f64);
            let d = ((u - 0.78) * (u - 0.78) + (w - 0.8) * (w - 0.8)).sqrt();
            let k = 0.7 + 3.0 * smooth(0.45, 0.0, d) + 36.0 * smooth(0.062, 0.056, d);
            light.extend(photo(u, w).map(|t| (pow(t, 2.2) * k) as f32));
            light.push(1.0);
        }
    }
    c.floats(p, "light", 0, N, RGBA16F, &light);
    c.set(p, "stops", 1, &[0.5]);
    Ok(Box::new(move |c| {
        c.picture([0.0; 3]);
        for k in 0..3 {
            let m = M4::shift([0.0, 0.667 - 0.667 * f64::from(k), 0.0]) * M4::scale([1.0, 0.325, 1.0]);
            c.place(p, MVP, m, M4::ID);
            c.int(p, "curve", k);
            c.draw(v);
        }
    }))
}

/// Flat bands of light, a hard highlight and a dark rim.
fn toon(c: &Cx) -> Result<Frame, String> {
    let p = c.program()?;
    let v = c.mesh(p, &ornament(), LONG);
    let eye = [0.0, 0.9, 3.6];
    c.place(p, VIEW_PROJ, camera(eye, [0.0; 3], 40.0), M4::turn(UP, 0.3));
    c.set3(p, "u_lightDir", norm([0.5, 0.8, 0.6]));
    c.set3(p, "u_eye", eye);
    c.set3(p, "u_color", [1.0, 0.55, 0.15]);
    Ok(Box::new(move |c| {
        c.picture([0.75, 0.85, 0.9]);
        c.draw(v);
    }))
}

/// The photograph through a cheap lens: dark corners, colour fringes,
/// grain.
fn vignette(c: &Cx) -> Result<Frame, String> {
    filter(c, "u_tex", |c, p| {
        c.set(p, "u_resolution", 2, &[512.0; 2]);
        c.set(p, "u_params", 3, &[0.3, 0.75, 0.05]);
        c.set(p, "u_time", 1, &[1.25]);
    })
}

/// Four waves with ripples on them that mirror the sky.
fn water(c: &Cx) -> Result<Frame, String> {
    let p = c.program()?;
    let m = Mesh::surface(150, 150, |u, v| [24.0 * u - 12.0, 4.0 - 28.0 * v, 0.0]);
    let at = m.pos.iter().flat_map(|q| [q[0] as f32, q[1] as f32]).collect();
    let v = c.vao(p, &[("a_pos", 2, at, 0)], &m.idx);
    let eye = [0.0, 2.2, 6.0];
    c.m4(p, "u_viewProj", &[camera(eye, [0.0, 0.2, 0.0], 50.0)]);
    c.set(p, "u_time", 1, &[2.0]);
    let waves = [
        ([0.8, 0.6], 0.16, 1.1, 1.2),
        ([-0.6, 0.8], 0.1, 1.9, 1.6),
        ([0.98, -0.2], 0.05, 3.1, 2.1),
        ([0.1, 0.99], 0.035, 4.7, 2.6f32),
    ];
    for (i, (dir, amp, freq, speed)) in waves.into_iter().enumerate() {
        c.set(p, &format!("u_waves[{i}].dir"), 2, &dir);
        c.set(p, &format!("u_waves[{i}].amp"), 1, &[amp]);
        c.set(p, &format!("u_waves[{i}].freq"), 1, &[freq]);
        c.set(p, &format!("u_waves[{i}].speed"), 1, &[speed]);
    }
    c.image(p, "u_ripples", 0, &Image::bumps(256, 0.12, |u, v| clouds(u, v, 8, 110)), REPEAT);
    c.sky(p, "u_sky", 1);
    c.set3(p, "u_eye", eye);
    c.set3(p, "u_deep", [0.02, 0.16, 0.22]);
    Ok(Box::new(move |c| {
        c.picture([0.75, 0.82, 0.9]);
        c.draw(v);
    }))
}
