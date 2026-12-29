// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
attribute vec4 a_position;
attribute vec3 a_normal;
attribute vec3 a_tangent;
attribute vec2 a_uv;
uniform mat4 u_mvp;
uniform mat3 u_model;
varying vec2 v_uv;
varying mat3 v_tbn;
void main() {
    vec3 n = normalize(u_model * a_normal);
    vec3 t = normalize(u_model * a_tangent);
    v_tbn[0] = t;
    v_tbn[1] = cross(n, t);
    v_tbn[2] = n;
    v_uv = a_uv;
    gl_Position = u_mvp * a_position;
}
