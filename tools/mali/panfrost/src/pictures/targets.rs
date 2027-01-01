// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Two pictures of a pass into four render targets of four formats (OpenGL
//! ES 3.0): a colour (RGBA8), a normal (RGB10_A2), a light brighter than one
//! (RGBA16F) and the number of the object (RGBA8UI). `targets_sheet` shows
//! the four side by side; `targets_ids` puts them together, with a line
//! where the integer target says that one object ends. `targets_level` is
//! `targets_sheet` with the normal and the number in level 1 of a larger
//! texture, whose rows lie as level 0's do: the same picture.

use super::draw::*;
use super::gl::*;
use super::math::*;
use super::mesh::*;
use super::scenes::{camera, Scene, LONG, UP, YARD_AT, YARD_EYE};

/// This file's pictures, in name order.
pub const TARGETS: &[Scene] = &[
    Scene { name: "targets_ids", vs: SCREEN_VS, fs: IDS_FS, setup: show },
    Scene { name: "targets_level", vs: SCREEN_VS, fs: SHEET_FS, setup: show_level },
    Scene { name: "targets_sheet", vs: SCREEN_VS, fs: SHEET_FS, setup: show },
];

const PASS_VS: &str = "#version 300 es
uniform highp mat4 u_mvp;
uniform highp mat4 u_model;
uniform highp mat3 u_normal;
in highp vec4 a_pos;
in highp vec3 a_normal;
out highp vec3 v_normal;
out highp vec3 v_at;
void main() {
    gl_Position = u_mvp * a_pos;
    v_normal = u_normal * a_normal;
    v_at = (u_model * a_pos).xyz;
}
";

const PASS_FS: &str = "#version 300 es
precision highp float;
precision highp int;
uniform vec4 u_base;
uniform vec3 u_sun;
uniform vec3 u_eye;
uniform int u_id;
in vec3 v_normal;
in vec3 v_at;
layout(location = 0) out vec4 o_base;
layout(location = 1) out vec4 o_normal;
layout(location = 2) out vec4 o_light;
layout(location = 3) out uvec4 o_id;
void main() {
    vec3 n = normalize(v_normal);
    vec3 h = normalize(u_sun + normalize(u_eye - v_at));
    float shine = 12.0 * pow(max(dot(n, h), 0.0), 60.0);
    float day = max(dot(n, u_sun), 0.0);
    o_base = u_base;
    o_normal = vec4(n * 0.5 + 0.5, 1.0);
    o_light = vec4(vec3(0.15, 0.18, 0.25) + day * vec3(1.6, 1.5, 1.3) + shine, 1.0);
    o_id = uvec4(uint(u_id), 0u, 0u, 255u);
}
";

const SCREEN_VS: &str = "#version 300 es
in highp vec2 a_pos;
void main() {
    gl_Position = vec4(a_pos, 0.0, 1.0);
}
";

/// The four targets at half size: colour and normal above, light and object
/// below.
const SHEET_FS: &str = "#version 300 es
precision highp float;
precision highp int;
uniform highp sampler2D u_base;
uniform highp sampler2D u_normal;
uniform highp sampler2D u_light;
uniform highp usampler2D u_id;
layout(location = 0) out vec4 o_color;
void main() {
    ivec2 at = ivec2(gl_FragCoord.xy);
    ivec2 texel = (at * 2) % 512;
    vec3 base = texelFetch(u_base, texel, 0).rgb;
    vec3 normal = texelFetch(u_normal, texel, 0).rgb;
    vec3 light = texelFetch(u_light, texel, 0).rgb;
    float id = float(texelFetch(u_id, texel, 0).r);
    vec3 object = min(id, 1.0) * (0.5 + 0.5 * cos(id * 1.9 + vec3(0.0, 2.1, 4.2)));
    vec3 above = at.x < 256 ? base : normal;
    vec3 below = at.x < 256 ? light / (light + 1.0) : object;
    vec3 c = at.y < 256 ? below : above;
    o_color = vec4(c, 1.0);
}
";

/// The lit colour, and a dark line where the object's number changes.
const IDS_FS: &str = "#version 300 es
precision highp float;
precision highp int;
uniform highp sampler2D u_base;
uniform highp sampler2D u_normal;
uniform highp sampler2D u_light;
uniform highp usampler2D u_id;
layout(location = 0) out vec4 o_color;
void main() {
    ivec2 at = ivec2(gl_FragCoord.xy);
    ivec2 far = min(at + 2, ivec2(511));
    uint id = texelFetch(u_id, at, 0).r;
    uint right = texelFetch(u_id, ivec2(far.x, at.y), 0).r;
    uint above = texelFetch(u_id, ivec2(at.x, far.y), 0).r;
    bool edge = id != right || id != above;
    vec3 light = texelFetch(u_light, at, 0).rgb * texelFetch(u_base, at, 0).rgb;
    vec3 c = light / (light + 0.6);
    c *= 0.8 + 0.2 * texelFetch(u_normal, at, 0).g;
    o_color = vec4(edge ? vec3(0.02, 0.02, 0.05) : c, 1.0);
}
";

/// A floor with a torus, a ball and a box, each its own object, drawn into
/// the four targets, then the scene's own shader over the whole picture.
fn show(c: &Cx) -> Result<Frame, String> {
    draw(c, false)
}

/// The same, every second target a level past 0.
fn show_level(c: &Cx) -> Result<Frame, String> {
    draw(c, true)
}

fn draw(c: &Cx, level: bool) -> Result<Frame, String> {
    const FORMATS: [(u32, u32, u32); 4] = [
        (RGBA8, RGBA, UNSIGNED_BYTE),
        (RGB10_A2, RGBA, UNSIGNED_INT_2_10_10_10_REV),
        (RGBA16F, RGBA, HALF_FLOAT),
        (RGBA8UI, RGBA_INTEGER, UNSIGNED_BYTE),
    ];
    let (fbo, textures) = c.targets(SIZE, &FORMATS, level);
    let pass = c.program_of(PASS_VS, PASS_FS)?;
    c.set3(pass, "u_sun", norm([-0.55, 1.0, 0.45]));
    c.set3(pass, "u_eye", YARD_EYE);
    let objects = [
        (Mesh::floor(3.0), M4::ID, [0.75, 0.72, 0.65]),
        (Mesh::torus(0.6, 0.18), M4::shift([-0.9, 0.85, 0.2]) * M4::turn([1.0, 0.0, 0.0], 1.25), [0.95, 0.55, 0.2]),
        (Mesh::sphere(0.5), M4::shift([0.75, 0.5, 0.9]), [0.25, 0.6, 0.95]),
        (Mesh::cube([0.35, 0.8, 0.35]), M4::shift([0.9, 0.8, -0.9]) * M4::turn(UP, 0.4), [0.35, 0.8, 0.4]),
    ];
    let objects = objects.map(|(m, model, base)| (c.mesh(pass, &m, LONG), model, base));
    let shown = c.program()?;
    let sheet = c.vao(shown, &[("a_pos", 2, vec![-1.0, -1.0, 1.0, -1.0, -1.0, 1.0, 1.0, 1.0], 0)], &[0, 1, 2, 2, 1, 3]);
    for (k, name) in ["u_base", "u_normal", "u_light", "u_id"].into_iter().enumerate() {
        c.int(shown, name, k as i32);
    }
    Ok(Box::new(move |c| {
        for k in 0..4 {
            c.bind(k, 0);
        }
        let sky = [0.35, 0.5, 0.75];
        c.pass_targets(
            fbo,
            SIZE,
            &[Ok([1.0; 4]), Ok([0.5, 0.5, 0.5, 1.0]), Ok([sky[0], sky[1], sky[2], 1.0]), Err([0, 0, 0, 255])],
        );
        c.using(pass);
        for (k, &(v, model, base)) in objects.iter().enumerate() {
            c.place(pass, ["u_mvp", "u_model", "u_normal"], camera(YARD_EYE, YARD_AT, 40.0) * model, model);
            c.set(pass, "u_base", 4, &[base[0], base[1], base[2], 1.0]);
            c.int(pass, "u_id", k as i32 + 1);
            c.draw(v);
        }
        c.using(shown);
        for (k, &t) in textures.iter().enumerate() {
            c.bind(k as u32, t);
        }
        c.picture([0.0; 3]);
        c.draw(sheet);
    }))
}
