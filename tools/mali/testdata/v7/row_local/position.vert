// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
// The position as a row vector held in a local, and a product in another.
uniform mat4 u_mvp;
uniform mat4 u_model;
uniform mediump mat3 u_normal;
attribute vec3 a_position;
attribute mediump vec3 a_normal;
varying mediump vec3 v_normal;
varying vec4 v_at;
void main() {
    vec4 p = vec4(a_position, 1.0);
    gl_Position = p * u_mvp;
    vec4 at = vec4(a_position * 2.0, 1.0) * u_model;
    v_at = at * u_mvp;
    mediump vec3 n = a_normal * 2.0 - 1.0;
    v_normal = n * u_normal;
}
