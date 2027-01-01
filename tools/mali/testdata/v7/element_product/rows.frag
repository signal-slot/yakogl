// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
precision mediump float;
struct Paint {
    mat4 mix_of;
    vec4 base;
};
uniform Paint u_paint;
uniform mat4 u_tint;
uniform highp vec4 u_wide;
varying vec3 v_normal;
void main() {
    gl_FragColor = u_paint.base * u_paint.mix_of * v_normal.x + u_wide * u_tint;
}
