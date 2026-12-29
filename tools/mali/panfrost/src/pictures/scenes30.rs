// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The scenes of the 30 programs of tools/mali/testdata/app30, after
//! scenes.rs's: lit surfaces, screen effects, instancing and the shapes a
//! user interface is made of.

use super::draw::*;
use super::gl::*;
use super::image::*;
use super::math::*;
use super::mesh::*;
use super::scenes::{
    camera, courtyard, ornament, photo_image, Scene, DARK, FLAT_FS, LONG, PACK_VS, UP, YARD_AT, YARD_EYE,
};
use std::f64::consts::PI;

scenes! { "app30" MORE
    barrel bumpdx cel cells colmat depthfade dissolve flat fxaa gauge
    gausswin gradnoise grass hair holo lights outline packz quat screendoor
    sh9 sharpen sprite stops swell triplanar uiborder uiring uishadow yuv
}

const EYE: V3 = [0.0, 0.9, 3.6];
const SUN: V3 = [0.5, 0.8, 0.6];
/// How the lit scenes stand: turned by this about the vertical.
const TURN: f64 = 0.3;

/// `m` turned, seen from [`EYE`], with the common vertex shader's uniforms.
fn stand(c: &Cx, p: u32, m: &Mesh) -> Vao {
    let model = M4::turn(UP, TURN);
    c.m4(p, "u_mvp", &[camera(EYE, [0.0; 3], 40.0) * model]);
    c.m4(p, "u_model", &[model]);
    c.m3(p, "u_normal", &model.flat3());
    c.mesh(p, m, LONG)
}

/// [`stand`] with everything `big` times the size and as much farther: the
/// same picture, with derivatives of the position that 16 bits hold.
fn stand_big(c: &Cx, p: u32, m: &Mesh, big: f64) -> Vao {
    let model = M4::turn(UP, TURN) * M4::scale([big; 3]);
    let eye = M4::view(mul(EYE, big), [0.0; 3]);
    c.m4(p, "u_mvp", &[M4::lens(40.0, 0.1 * big, 10.0 * big) * eye * model]);
    c.m4(p, "u_model", &[model]);
    c.m3(p, "u_normal", &M4::turn(UP, TURN).flat3());
    c.mesh(p, m, LONG)
}

fn once(v: Vao, colour: V3) -> Result<Frame, String> {
    Ok(Box::new(move |c| {
        c.picture(colour.map(|x| x as f32));
        c.draw(v);
    }))
}

/// A screen filter's two triangles, with the coordinates as an attribute.
fn sheet(c: &Cx, p: u32) -> Vao {
    let at = vec![-1.0, -1.0, 1.0, -1.0, -1.0, 1.0, 1.0, 1.0];
    let uv = vec![0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 1.0, 1.0];
    c.vao(p, &[("a_pos", 2, at, 0), ("a_uv", 2, uv, 0)], &[0, 1, 2, 2, 1, 3])
}

/// The photograph through a filter with its own uniforms.
fn over_photo(c: &Cx, set: impl Fn(&Cx, u32)) -> Result<Frame, String> {
    let p = c.program()?;
    let v = sheet(c, p);
    c.image(p, "u_image", 0, &photo_image(), CLAMP);
    set(c, p);
    once(v, [0.0; 3])
}

/// Rectangles of a user interface, in pixels of the 512x512 screen with y
/// down: `x, y, width, height`, how far the quad reaches past it, and its
/// colour. `set` gives the uniforms of the k-th.
fn panels(c: &Cx, rects: &'static [([f32; 4], f32, [f32; 4])], set: fn(&Cx, u32, usize)) -> Result<Frame, String> {
    let p = c.program()?;
    c.set(p, "u_screen", 2, &[512.0; 2]);
    let v: Vec<Vao> = rects
        .iter()
        .map(|&([x, y, w, h], m, tint)| {
            let at = vec![x - m, y - m, x + w + m, y - m, x - m, y + h + m, x + w + m, y + h + m];
            c.vao(p, &[("a_pos", 2, at, 0), ("a_color", 4, tint.repeat(4), 0)], &[0, 1, 2, 2, 1, 3])
        })
        .collect();
    Ok(Box::new(move |c| {
        c.picture([0.86, 0.88, 0.92]);
        c.blend(ONE, ONE_MINUS_SRC_ALPHA);
        for (k, (r, _, _)) in rects.iter().enumerate() {
            c.set(p, "u_rect", 4, r);
            set(c, p, k);
            c.draw(v[k]);
        }
    }))
}

/* ---- one function per effect -------------------------------------------- */

/// The photograph on a bent tube with scan lines.
fn barrel(c: &Cx) -> Result<Frame, String> {
    over_photo(c, |c, p| {
        c.set(p, "u_size", 2, &[128.0; 2]);
        c.set(p, "u_curve", 1, &[0.12]);
    })
}

/// Studs from a normal map, in the frame the derivatives give. The size is
/// for the mediump shader, which squares products of derivatives.
fn bumpdx(c: &Cx) -> Result<Frame, String> {
    let p = c.program()?;
    let v = stand_big(c, p, &ornament().tiled(8.0, 4.0), 16.0);
    c.image(p, "u_bump", 0, &Image::bumps(128, 0.5, studs(2.0)), REPEAT);
    c.set3(p, "u_sun", norm(SUN));
    once(v, [0.08, 0.09, 0.12])
}

/// Three bands of light from a ramp, with a dark rim.
fn cel(c: &Cx) -> Result<Frame, String> {
    let p = c.program()?;
    let v = stand(c, p, &ornament());
    let ramp = Image::rgb(64, |u, _| [0.3 + 0.35 * f64::from(u > 0.5) + 0.35 * f64::from(u > 0.8); 3]);
    c.image(p, "u_ramp", 0, &ramp, CLAMP);
    c.set3(p, "u_sun", norm(SUN));
    c.set3(p, "u_eye", EYE);
    c.set(p, "u_base", 4, &[0.3, 0.75, 1.0, 1.0]);
    once(v, [0.9, 0.85, 0.7])
}

/// Cells about moving points, by the two nearest.
fn cells(c: &Cx) -> Result<Frame, String> {
    let p = c.program()?;
    let v = sheet(c, p);
    c.set(p, "u_time", 1, &[1.5]);
    c.set3(p, "u_line", [0.05, 0.1, 0.15]);
    c.set3(p, "u_fill", [0.3, 0.8, 0.65]);
    once(v, [0.0; 3])
}

/// Sepia by a colour matrix, on a picture whose alpha falls to one side.
fn colmat(c: &Cx) -> Result<Frame, String> {
    let p = c.program()?;
    let v = sheet(c, p);
    let mut i = Image::new(512, |u, w| {
        let a = smooth(0.02, 0.4, u);
        let k = mul(photo(u, w), a);
        [k[0], k[1], k[2], a]
    });
    i.levels.truncate(1);
    c.image(p, "u_image", 0, &i, CLAMP);
    let m =
        M4([[0.393, 0.349, 0.272, 0.0], [0.769, 0.686, 0.534, 0.0], [0.189, 0.168, 0.131, 0.0], [0.0, 0.0, 0.0, 1.0]]);
    c.m4(p, "u_matrix", &[m]);
    c.set(p, "u_offset", 4, &[0.02, 0.0, 0.04, 0.0]);
    Ok(Box::new(move |c| {
        c.picture([0.1, 0.4, 0.45]);
        c.blend(ONE, ONE_MINUS_SRC_ALPHA);
        c.draw(v);
    }))
}

/// Smoke cards that fade where they come near the courtyard's things.
fn depthfade(c: &Cx) -> Result<Frame, String> {
    const LENS: [f64; 2] = [1.0, 20.0];
    let see = M4::lens(40.0, LENS[0], LENS[1]) * M4::view(YARD_EYE, YARD_AT);
    let yard = courtyard();
    let q = c.program_of(PACK_VS, FLAT_FS)?;
    let shape = c.mesh(q, &yard, LONG);
    c.m4(q, "u_light", &[see]);
    let s = c.program_of(BODY_VS, BODY_FS)?;
    let body = c.mesh(s, &yard, LONG);
    c.m4(s, "u_mvp", &[see]);
    c.set3(s, "u_tint", [0.5, 0.55, 0.7]);
    let p = c.program()?;
    let mut cards = vec![];
    for (x, z, r) in [(-1.3, 0.9, 1.0), (0.5, 0.1, 1.2), (1.2, 1.6, 0.9)] {
        cards.push(Mesh::quad().at(M4::shift([x, 0.6, z]) * M4::scale([r; 3])));
    }
    let v = c.mesh(p, &Mesh::all(&cards), LONG);
    c.m4(p, "u_mvp", &[see]);
    let (fbo, map) = c.target(p, "u_depth", 0, SIZE, false, NEAREST);
    let smoke = Image::new(128, |u, w| {
        let k = puff(u, w) * (0.5 + 0.5 * clouds(u, w, 4, 90));
        [0.95, 0.9, 0.85, k]
    });
    c.image(p, "u_smoke", 1, &smoke, CLAMP);
    c.set(p, "u_range", 2, &LENS.map(|x| x as f32));
    c.set(p, "u_soft", 1, &[0.6]);
    Ok(Box::new(move |c| {
        c.bind(0, 0);
        c.pass(fbo, SIZE, [1.0; 4]);
        c.using(q);
        c.draw(shape);
        c.bind(0, map);
        c.picture([0.1, 0.15, 0.3]);
        c.using(s);
        c.draw(body);
        c.using(p);
        c.blend(SRC_ALPHA, ONE_MINUS_SRC_ALPHA);
        c.draw(v);
    }))
}

/// A surface burning away along a noise.
fn dissolve(c: &Cx) -> Result<Frame, String> {
    let p = c.program()?;
    let v = stand(c, p, &ornament().tiled(3.0, 2.0));
    c.image(p, "u_albedo", 0, &Image::rgb(256, brick_colour), REPEAT);
    let grain = Image::rgb(128, |u, w| [smooth(0.2, 0.8, clouds(u, w, 4, 91)); 3]);
    c.image(p, "u_noise", 1, &grain, REPEAT);
    c.set(p, "u_amount", 1, &[0.42]);
    c.set3(p, "u_ember", [1.0, 0.45, 0.1]);
    once(v, [0.08, 0.09, 0.12])
}

/// Facets from the derivatives of the position. The scene is 16 times the
/// size of the others and as much farther: the mediump shader squares the
/// cross product of two derivatives, which underflows 16 bits otherwise.
fn flat(c: &Cx) -> Result<Frame, String> {
    let p = c.program()?;
    let coarse = Mesh::all(&[
        Mesh::surface(14, 8, |u, w| {
            let (a, b) = (2.0 * PI * u, 2.0 * PI * w);
            let r = 0.95 + 0.26 * cos(b);
            [r * cos(a), 0.26 * sin(b), -r * sin(a)]
        })
        .at(M4::turn(norm([1.0, 0.0, 0.35]), 0.9)),
        Mesh::surface(10, 7, |u, w| mul(ball(u, w), 0.52)),
    ]);
    let v = stand_big(c, p, &coarse, 16.0);
    c.set3(p, "u_sun", SUN);
    c.set3(p, "u_color", [0.95, 0.6, 0.3]);
    once(v, [0.08, 0.09, 0.12])
}

/// The jagged edges of a coarse picture made smooth.
fn fxaa(c: &Cx) -> Result<Frame, String> {
    let p = c.program()?;
    let v = sheet(c, p);
    let mut i = Image::rgb(128, |u, w| {
        let (x, y) = (u - 0.5, w - 0.5);
        let ring = (x * x + y * y).sqrt();
        if (0.3..0.38).contains(&ring) || (y - 0.35 * x).abs() < 0.03 || (x + 0.2 * y).abs() < 0.02 {
            [0.95, 0.9, 0.6]
        } else {
            [0.1, 0.2, 0.45]
        }
    });
    i.levels.truncate(1);
    c.image(p, "u_image", 0, &i, CLAMP);
    c.set(p, "u_texel", 2, &[1.0 / 128.0; 2]);
    once(v, [0.0; 3])
}

/// An instrument with eleven marks and a needle.
fn gauge(c: &Cx) -> Result<Frame, String> {
    let p = c.program()?;
    let v = sheet(c, p);
    c.set(p, "u_value", 1, &[0.68]);
    c.set3(p, "u_needle", [1.0, 0.25, 0.15]);
    c.set3(p, "u_marks", [0.8, 0.9, 1.0]);
    once(v, [0.0; 3])
}

/// A slanted blur of seven samples, its weights in a local array.
fn gausswin(c: &Cx) -> Result<Frame, String> {
    over_photo(c, |c, p| c.set(p, "u_step", 2, &[3.0 / 512.0, 2.0 / 512.0]))
}

/// Gradient noise from eight directions.
fn gradnoise(c: &Cx) -> Result<Frame, String> {
    let p = c.program()?;
    let v = sheet(c, p);
    c.set(p, "u_time", 1, &[0.35]);
    let d: Vec<f32> = (0..8)
        .flat_map(|k| {
            let a = PI * f64::from(k) / 4.0 + 0.2;
            [cos(a) as f32, sin(a) as f32]
        })
        .collect();
    c.set(p, "u_dirs", 2, &d);
    once(v, [0.0; 3])
}

/// A field of blades, instanced and bent by the wind.
fn grass(c: &Cx) -> Result<Frame, String> {
    let p = c.program()?;
    let at = vec![-0.16, 0.0, 0.0, 0.16, 0.0, 0.0, -0.16, 0.7, 0.0, 0.16, 0.7, 0.0];
    let uv = vec![0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 1.0, 1.0];
    let mut each = vec![];
    for k in 0..500 {
        let r = |s| cell(k, 0, s) as f32;
        each.extend([5.0 * r(80) - 2.5, 0.0, 5.0 * r(81) - 2.5, std::f32::consts::TAU * r(82)]);
    }
    let v = c.vao(p, &[("a_pos", 3, at, 0), ("a_uv", 2, uv, 0), ("a_blade", 4, each, 1)], &[0, 1, 2, 2, 1, 3]);
    c.m4(p, "u_view_proj", &[camera([0.0, 1.7, 4.6], [0.0, 0.2, 0.0], 45.0)]);
    c.set(p, "u_time", 1, &[2.0]);
    c.set(p, "u_wind", 2, &[0.22, 0.05]);
    let blade = Image::new(64, |u, w| {
        let k = (u * 4.0).fract() - 0.5;
        let tall = 0.65 + 0.35 * cell((u * 4.0) as i64, 0, 83);
        let inside = k.abs() < 0.42 * (1.0 - w / tall);
        [0.25 + 0.35 * w, 0.6 + 0.2 * w, 0.15, if inside { 1.0 } else { 0.0 }]
    });
    c.image(p, "u_blade", 0, &blade, CLAMP);
    Ok(Box::new(move |c| {
        c.picture([0.55, 0.75, 0.95]);
        c.draw_as(TRIANGLES, v, 500);
    }))
}

/// A ball of strands with the two highlights of hair.
fn hair(c: &Cx) -> Result<Frame, String> {
    let p = c.program()?;
    let m = Mesh::sphere(1.05);
    /* a strand runs from pole to pole */
    let along: Vec<V3> =
        m.n.iter()
            .map(|&n| {
                let t = sub(UP, mul(n, dot(UP, n)));
                if dot(t, t) < 1e-9 {
                    [1.0, 0.0, 0.0]
                } else {
                    norm(t)
                }
            })
            .collect();
    let uv = m.uv.iter().flat_map(|t| [t[0] as f32 * 4.0, t[1] as f32]).collect();
    let v = c.vao(p, &[("a_pos", 3, f3(&m.pos), 0), ("a_tangent", 3, f3(&along), 0), ("a_uv", 2, uv, 0)], &m.idx);
    let model = M4::turn(UP, TURN);
    c.m4(p, "u_mvp", &[camera(EYE, [0.0; 3], 40.0) * model]);
    c.m4(p, "u_model", &[model]);
    let strands = Image::rgb(128, |u, w| {
        let k = 0.6 + 0.4 * noise(u * 64.0, w * 2.0, 64, 92);
        mul([0.55, 0.3, 0.14], k)
    });
    c.image(p, "u_strands", 0, &strands, REPEAT);
    c.set3(p, "u_sun", norm(SUN));
    c.set3(p, "u_eye", EYE);
    once(v, [0.75, 0.8, 0.85])
}

/// A hologram: a glowing rim and lines across, added to the picture.
fn holo(c: &Cx) -> Result<Frame, String> {
    let p = c.program()?;
    let v = stand(c, p, &ornament());
    c.set3(p, "u_eye", EYE);
    c.set(p, "u_glow", 4, &[0.3, 0.9, 1.0, 1.0]);
    c.set(p, "u_time", 1, &[1.37]);
    Ok(Box::new(move |c| {
        c.picture([0.02, 0.03, 0.08]);
        c.blend(ONE, ONE);
        c.draw(v);
    }))
}

/// Five lamps of eight, by a loop that stops at a uniform's count.
fn lights(c: &Cx) -> Result<Frame, String> {
    let p = c.program()?;
    let m = Mesh::all(&[ornament(), Mesh::floor(3.0).tiled(6.0, 6.0).at(M4::shift([0.0, -1.0, 0.0]))]);
    let v = stand(c, p, &m);
    let (mut at, mut tint) = (vec![], vec![]);
    for k in 0..8 {
        let a = 2.0 * PI * f64::from(k) / 5.0;
        at.push([1.7 * cos(a), 0.3 + 0.2 * f64::from(k), 1.7 * sin(a)]);
        let h = |s: f64| 0.6 + 0.6 * cos(a + s);
        /* those past the count must not light anything */
        tint.push(if k < 5 { mul([h(0.0), h(2.1), h(4.2)], 1.6) } else { [30.0, 0.0, 30.0] });
    }
    c.int(p, "u_count", 5);
    c.set(p, "u_light_pos", 3, &f3(&at));
    c.set(p, "u_light_color", 3, &f3(&tint));
    c.set3(p, "u_eye", EYE);
    c.image(p, "u_albedo", 0, &Image::rgb(64, chequer(2.0, [0.95; 3], [0.55, 0.6, 0.65])), REPEAT);
    once(v, [0.02, 0.02, 0.04])
}

const BODY_VS: &str = "attribute vec3 a_pos;
attribute vec3 a_normal;
uniform mat4 u_mvp;
varying vec3 v_normal;
void main() {
    v_normal = a_normal;
    gl_Position = u_mvp * vec4(a_pos, 1.0);
}
";
const BODY_FS: &str = "precision highp float;
varying vec3 v_normal;
uniform vec3 u_tint;
void main() {
    gl_FragColor = vec4(u_tint * (0.55 + 0.45 * normalize(v_normal).y), 1.0);
}
";

/// A line of six pixels about a body, from the body grown along its normals.
fn outline(c: &Cx) -> Result<Frame, String> {
    let m = ornament();
    let model = M4::turn(UP, TURN);
    let see = camera(EYE, [0.0; 3], 40.0);
    let s = c.program_of(BODY_VS, BODY_FS)?;
    let body = c.mesh(s, &m, LONG);
    c.m4(s, "u_mvp", &[M4::shift([0.0, 0.0, -0.002]) * see * model]);
    c.set3(s, "u_tint", [0.95, 0.8, 0.35]);
    let p = c.program()?;
    let v = c.mesh(p, &m, LONG);
    c.m4(p, "u_mvp", &[see * model]);
    c.m3(p, "u_normal", &(M4::view(EYE, [0.0; 3]) * model).flat3());
    c.set(p, "u_pixel", 2, &[2.0 / 512.0; 2]);
    c.set(p, "u_width", 1, &[6.0]);
    c.set(p, "u_ink", 4, &[0.05, 0.05, 0.25, 1.0]);
    Ok(Box::new(move |c| {
        c.picture([0.8, 0.9, 0.85]);
        c.using(p);
        c.draw(v);
        c.using(s);
        c.draw(body);
    }))
}

/// The courtyard's depth from the light, packed in four bytes.
fn packz(c: &Cx) -> Result<Frame, String> {
    let p = c.program()?;
    let v = c.mesh(p, &courtyard(), LONG);
    let see = M4::lens(40.0, 4.0, 11.0) * M4::view(YARD_EYE, YARD_AT);
    c.m4(p, "u_light", &[see]);
    once(v, [1.0; 3])
}

/// Boxes that each have a quaternion, a place and a size.
fn quat(c: &Cx) -> Result<Frame, String> {
    let p = c.program()?;
    let m = Mesh::cube([1.0; 3]);
    let (mut turn, mut place) = (vec![], vec![]);
    for k in 0..64 {
        let r = |s| cell(k, 0, s);
        let axis = norm([r(84) - 0.5, r(85) - 0.5, r(86) - 0.5]);
        let a = PI * r(87);
        turn.extend(axis.map(|x| (x * sin(a)) as f32));
        turn.push(cos(a) as f32);
        let g = [k % 8, k / 8].map(|x| x as f32 * 0.42 - 1.47);
        place.extend([g[0], g[1], 0.4 * r(88) as f32, 0.09 + 0.06 * r(89) as f32]);
    }
    let attrs =
        [("a_pos", 3, f3(&m.pos), 0), ("a_normal", 3, f3(&m.n), 0), ("a_turn", 4, turn, 1), ("a_place", 4, place, 1)];
    let v = c.vao(p, &attrs, &m.idx);
    c.m4(p, "u_view_proj", &[camera([0.5, 0.8, 4.6], [0.0; 3], 44.0)]);
    c.set3(p, "u_low", [0.25, 0.1, 0.35]);
    c.set3(p, "u_high", [1.0, 0.85, 0.5]);
    Ok(Box::new(move |c| {
        c.picture(DARK);
        c.draw_as(TRIANGLES, v, 64);
    }))
}

/// Half transparent by leaving pixels out.
fn screendoor(c: &Cx) -> Result<Frame, String> {
    let p = c.program()?;
    let v = stand(c, p, &ornament());
    c.set(p, "u_color", 4, &[0.95, 0.35, 0.3, 1.0]);
    c.set(p, "u_opacity", 1, &[0.55]);
    once(v, [0.9, 0.92, 0.95])
}

/// Light from nine coefficients of a sky.
fn sh9(c: &Cx) -> Result<Frame, String> {
    let p = c.program()?;
    let v = stand(c, p, &ornament().tiled(8.0, 4.0));
    #[rustfmt::skip]
    let sky = [
        [0.55, 0.6, 0.7], [0.3, 0.35, 0.5], [0.25, 0.2, 0.1], [0.2, 0.1, 0.0],
        [0.1, 0.05, 0.0], [0.08, 0.1, 0.12], [-0.04, 0.0, 0.05], [0.12, 0.08, 0.02], [0.05, 0.0, -0.05],
    ];
    c.set(p, "u_sh", 3, &f3(&sky));
    c.image(p, "u_albedo", 0, &Image::rgb(64, chequer(2.0, [0.95; 3], [0.8, 0.75, 0.65])), REPEAT);
    once(v, [0.08, 0.09, 0.12])
}

/// The photograph with its detail raised.
fn sharpen(c: &Cx) -> Result<Frame, String> {
    over_photo(c, |c, p| {
        c.set(p, "u_texel", 2, &[1.5 / 512.0; 2]);
        c.set(p, "u_amount", 1, &[1.8]);
    })
}

/// The frames of a sheet, tinted, one of them flashing.
fn sprite(c: &Cx) -> Result<Frame, String> {
    let p = c.program()?;
    let v = c.vao(
        p,
        &[
            ("a_pos", 2, vec![-0.5, -0.5, 0.5, -0.5, -0.5, 0.5, 0.5, 0.5], 0),
            ("a_uv", 2, vec![0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 1.0, 1.0], 0),
        ],
        &[0, 1, 2, 2, 1, 3],
    );
    /* a mouth that opens over the eight frames */
    let mut i = Image::new(256, |u, w| {
        let k = (u * 4.0).floor() + 4.0 * (w * 4.0).floor();
        let (x, y) = ((u * 4.0).fract() - 0.5, (w * 4.0).fract() - 0.5);
        let r = (x * x + y * y).sqrt();
        let open = 0.15 * (k % 8.0);
        let shown = r < 0.42 && (x < 0.0 || y.abs() > open * x);
        [1.0, 0.9 - 0.8 * r, 0.3, if shown { 1.0 } else { 0.0 }]
    });
    i.levels.truncate(1);
    c.image(p, "u_sheet", 0, &i, CLAMP);
    c.set(p, "u_grid", 2, &[4.0; 2]);
    c.m4(p, "u_proj", &[M4::shift([-1.0, -1.0, 0.0]) * M4::scale([2.0 / 512.0, 2.0 / 512.0, 1.0])]);
    Ok(Box::new(move |c| {
        c.picture([0.2, 0.3, 0.35]);
        c.blend(SRC_ALPHA, ONE_MINUS_SRC_ALPHA);
        for k in 0..12 {
            let at = [k % 4, k / 4].map(|x| x as f32);
            c.int(p, "u_frame", k);
            c.set(p, "u_place", 4, &[76.0 + 120.0 * at[0], 106.0 + 150.0 * at[1], 110.0, 110.0]);
            c.set(p, "u_tint", 4, &[1.0, 1.0 - 0.3 * at[1], 1.0, 1.0 - 0.25 * at[1]]);
            c.set(p, "u_flash", 1, &[if k == 6 { 0.7 } else { 0.0 }]);
            c.draw(v);
        }
    }))
}

/// Round gradients of two, four and six stops.
fn stops(c: &Cx) -> Result<Frame, String> {
    const W: [f32; 4] = [1.0; 4];
    panels(
        c,
        &[
            ([20.0, 20.0, 220.0, 220.0], 0.0, W),
            ([272.0, 20.0, 220.0, 220.0], 0.0, [1.0, 1.0, 1.0, 0.6]),
            ([20.0, 272.0, 472.0, 220.0], 0.0, W),
        ],
        |c, p, k| {
            c.set(p, "u_at", 1, &[0.0, 0.3, 0.5, 0.65, 0.8, 1.0]);
            #[rustfmt::skip]
            let s = [
                1.0, 0.95, 0.7, 1.0,  0.95, 0.5, 0.2, 1.0,  0.7, 0.1, 0.3, 1.0,
                0.2, 0.1, 0.5, 1.0,  0.1, 0.5, 0.6, 1.0,  0.05, 0.1, 0.15, 1.0,
            ];
            c.set(p, "u_stop", 4, &s);
            c.int(p, "u_stops", 2 + 2 * k as i32);
        },
    )
}

/// A sea of four waves.
fn swell(c: &Cx) -> Result<Frame, String> {
    const N: u16 = 80;
    let p = c.program()?;
    let (mut at, mut idx) = (vec![], vec![]);
    for y in 0..=N {
        for x in 0..=N {
            at.extend([x, y].map(|v| (f32::from(v) / f32::from(N) - 0.5) * 12.0));
            if x < N && y < N {
                let k = y * (N + 1) + x;
                idx.extend([k, k + N + 1, k + 1, k + 1, k + N + 1, k + N + 2]);
            }
        }
    }
    let v = c.vao(p, &[("a_pos", 2, at, 0)], &idx);
    let eye = [0.0, 1.6, 6.5];
    c.m4(p, "u_view_proj", &[camera(eye, [0.0, 0.0, 0.0], 45.0)]);
    c.set(p, "u_time", 1, &[1.2]);
    #[rustfmt::skip]
    let waves = [
        0.8, 0.6, 0.22, 3.1,  -0.6, 0.8, 0.18, 1.9,  0.28, 0.96, 0.15, 1.1,  1.0, 0.0, 0.1, 0.7,
    ];
    c.set(p, "u_wave", 4, &waves);
    c.set3(p, "u_eye", eye);
    c.set3(p, "u_deep", [0.0, 0.12, 0.22]);
    c.set3(p, "u_sky", [0.75, 0.88, 1.0]);
    once(v, [0.85, 0.9, 1.0])
}

/// Bricks on the sides and moss on top, without coordinates.
fn triplanar(c: &Cx) -> Result<Frame, String> {
    let p = c.program()?;
    let v = stand(c, p, &ornament());
    c.image(p, "u_side", 0, &Image::rgb(256, brick_colour), REPEAT);
    let moss = |u, w| mix([0.15, 0.35, 0.1], [0.5, 0.75, 0.25], clouds(u, w, 8, 93));
    c.image(p, "u_top", 1, &Image::rgb(256, moss), REPEAT);
    c.set(p, "u_scale", 1, &[1.1]);
    once(v, [0.6, 0.75, 0.9])
}

/// Panels with four radii, a border and a gradient.
fn uiborder(c: &Cx) -> Result<Frame, String> {
    const W: [f32; 4] = [1.0; 4];
    panels(
        c,
        &[
            ([30.0, 30.0, 452.0, 200.0], 2.0, W),
            ([30.0, 260.0, 210.0, 210.0], 2.0, [1.0, 1.0, 1.0, 0.6]),
            ([270.5, 260.5, 212.0, 90.0], 2.0, W),
            ([270.25, 380.25, 212.0, 90.0], 2.0, [0.9, 0.6, 0.6, 1.0]),
        ],
        |c, p, k| {
            c.set(p, "u_radii", 4, &[[10.0, 40.0, 70.0, 0.0], [105.0; 4], [16.0; 4], [45.0; 4]][k]);
            c.set(p, "u_border", 1, &[[6.0, 14.0, 1.0, 0.0][k]]);
            c.set(p, "u_border_color", 4, &[0.1, 0.15, 0.3, 1.0]);
            c.set(p, "u_stop0", 4, &[0.35, 0.65, 1.0, 1.0]);
            c.set(p, "u_stop1", 4, &[0.95, 0.55, 0.75, 1.0]);
            c.set(p, "u_axis", 2, &[[1.0, 0.0], [0.5, 0.5], [0.0, 1.0], [1.0, 0.0]][k]);
        },
    )
}

/// Progress rings.
fn uiring(c: &Cx) -> Result<Frame, String> {
    panels(
        c,
        &[
            ([30.0, 30.0, 300.0, 300.0], 0.0, [0.1, 0.55, 0.9, 1.0]),
            ([350.0, 60.0, 130.0, 130.0], 0.0, [0.9, 0.4, 0.2, 1.0]),
            ([350.0, 220.0, 130.0, 260.0], 0.0, [0.2, 0.7, 0.3, 0.7]),
            ([60.0, 360.0, 120.0, 120.0], 0.0, [0.6, 0.2, 0.7, 1.0]),
        ],
        |c, p, k| {
            c.set(p, "u_progress", 1, &[[0.72, 0.25, 0.5, 1.0][k]]);
            c.set(p, "u_width", 1, &[[24.0, 4.0, 16.0, 8.0][k]]);
            c.set(p, "u_track", 4, &[0.35, 0.36, 0.4, 0.5]);
        },
    )
}

/// Soft shadows of boxes.
fn uishadow(c: &Cx) -> Result<Frame, String> {
    panels(
        c,
        &[
            ([90.0, 80.0, 332.0, 130.0], 80.0, [0.0, 0.0, 0.0, 0.7]),
            ([70.0, 320.0, 130.0, 110.0], 30.0, [0.1, 0.2, 0.7, 0.9]),
            ([300.0, 320.0, 130.0, 110.0], 60.0, [0.7, 0.1, 0.1, 0.9]),
        ],
        |c, p, k| c.set(p, "u_sigma", 1, &[[24.0, 3.0, 16.0][k]]),
    )
}

/// The photograph from a plane of brightness and two of colour, half as
/// large.
fn yuv(c: &Cx) -> Result<Frame, String> {
    let p = c.program()?;
    let v = sheet(c, p);
    let parts: [(&str, usize, V3, f64); 3] = [
        ("u_y", 512, [0.257, 0.504, 0.098], 0.0625),
        ("u_u", 256, [-0.148, -0.291, 0.439], 0.5),
        ("u_v", 256, [0.439, -0.368, -0.071], 0.5),
    ];
    for (k, (name, w, by, base)) in parts.into_iter().enumerate() {
        let mut i = Image::rgb(w, |u, y| [dot(photo(u, y), by) + base; 3]);
        i.levels.truncate(1);
        c.image(p, name, k as u32, &i, CLAMP);
    }
    once(v, [0.0; 3])
}
