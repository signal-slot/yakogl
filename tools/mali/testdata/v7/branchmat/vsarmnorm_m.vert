// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
attribute vec4 pos;
attribute highp vec4 c;
varying mediump vec4 o;
precision mediump float;
uniform mat3 m3;
void main() {
    vec4 u = c;
    vec3 a = u.x < 0.0 ? normalize(m3 * u.xyz) : u.xyz;
    o = vec4(a, 1.0);
    gl_Position = pos;
}
