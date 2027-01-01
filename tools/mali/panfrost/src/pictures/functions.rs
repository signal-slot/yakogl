// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A lit ornament in GLSL ES 3.00, with the shaders written in functions as
//! applications write them: a light and a material structure passed in, a
//! uniform array of lights in a loop, the matrices passed in, the light
//! summed in an `inout` structure, and a local array of colours passed to a
//! function that picks from it. At highp and at mediump.

use super::draw::*;
use super::math::*;
use super::scenes::{camera, ornament, Scene, DARK, LONG, UP};

/// A shader with its working precision.
macro_rules! shader {
    ($p:literal vertex) => {
        concat!(
            "#version 300 es
precision highp float;
in vec3 a_pos;
in vec3 a_normal;
uniform mat4 u_viewProj;
uniform mat4 u_model;
uniform mat3 u_normalMat;
out highp vec3 v_world;
out ",
            $p,
            " vec3 v_normal;
vec3 place(mat4 m, vec3 p) { return (m * vec4(p, 1.0)).xyz; }
vec3 turn(const in mat3 m, vec3 n) { return normalize(m * n); }
void main() {
    v_world = place(u_model, a_pos);
    v_normal = turn(u_normalMat, a_normal);
    gl_Position = u_viewProj * vec4(v_world, 1.0);
}
"
        )
    };
    ($p:literal fragment) => {
        concat!(
            "#version 300 es
precision ",
            $p,
            " float;
struct Light {
    highp vec3 position;
    vec3 color;
    float range;
};
struct Material {
    vec3 diffuse;
    vec3 specular;
    float shininess;
};
struct Shading {
    vec3 diffuse;
    vec3 specular;
};
in highp vec3 v_world;
in vec3 v_normal;
uniform Light u_lights[4];
uniform int u_count;
uniform Material u_material;
uniform highp vec3 u_eye;
layout(location = 0) out vec4 o_color;
float falloff(Light l, highp float d) {
    float x = clamp(1.0 - d / l.range, 0.0, 1.0);
    return x * x;
}
void shine(Light l, Material m, highp vec3 p, vec3 n, vec3 v, inout Shading s) {
    highp vec3 to = l.position - p;
    highp float d = length(to);
    vec3 dir = to / d;
    float lit = max(dot(n, dir), 0.0);
    vec3 light = l.color * falloff(l, d);
    s.diffuse += light * lit;
    if (lit > 0.0) {
        s.specular += light * pow(max(dot(n, normalize(dir + v)), 0.0), m.shininess);
    }
}
vec3 sky(vec3 ramp[3], float y) {
    return y < 0.0 ? mix(ramp[1], ramp[0], -y) : mix(ramp[1], ramp[2], y);
}
void main() {
    vec3 n = normalize(v_normal);
    vec3 v = normalize(u_eye - v_world);
    vec3 ramp[3];
    ramp[0] = vec3(0.10, 0.07, 0.05);
    ramp[1] = vec3(0.07, 0.07, 0.08);
    ramp[2] = vec3(0.08, 0.13, 0.22);
    Shading s;
    s.diffuse = sky(ramp, n.y);
    s.specular = vec3(0.0);
    for (int i = 0; i < u_count; i++) {
        shine(u_lights[i], u_material, v_world, n, v, s);
    }
    o_color = vec4(u_material.diffuse * s.diffuse + u_material.specular * s.specular, 1.0);
}
"
        )
    };
}

/// This file's pictures.
pub const FUNCTIONS: &[Scene] = &[
    Scene { name: "functions_h", vs: shader!("highp" vertex), fs: shader!("highp" fragment), setup: functions },
    Scene { name: "functions_m", vs: shader!("mediump" vertex), fs: shader!("mediump" fragment), setup: functions },
];

fn functions(c: &Cx) -> Result<Frame, String> {
    let p = c.program()?;
    let v = c.mesh(p, &ornament(), LONG);
    let eye = [0.0, 0.9, 3.6];
    c.place(p, ["u_viewProj", "u_model", "u_normalMat"], camera(eye, [0.0; 3], 40.0), M4::turn(UP, -0.4));
    c.set3(p, "u_eye", eye);
    c.set3(p, "u_material.diffuse", [0.85, 0.75, 0.6]);
    c.set3(p, "u_material.specular", [0.6; 3]);
    c.set(p, "u_material.shininess", 1, &[24.0]);
    let lamps = [
        ([1.8, 2.2, 2.4], [1.6, 1.5, 1.2], 6.0),
        ([-2.4, 0.6, 1.6], [0.3, 0.7, 2.2], 5.0),
        ([0.9, -2.2, 1.4], [2.0, 0.4, 0.3], 4.5),
        ([0.0, 0.0, 9.0], [9.0, 0.0, 9.0], 40.0), /* past u_count: must not light anything */
    ];
    for (i, (at, tint, range)) in lamps.into_iter().enumerate() {
        c.set3(p, &format!("u_lights[{i}].position"), at);
        c.set3(p, &format!("u_lights[{i}].color"), tint);
        c.set(p, &format!("u_lights[{i}].range"), 1, &[range]);
    }
    c.int(p, "u_count", 3);
    Ok(Box::new(move |c| {
        c.picture(DARK);
        c.draw(v);
    }))
}
