// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
attribute vec4 pos;
attribute highp vec4 c;
attribute mediump vec4 w;
varying mediump vec4 o;
precision mediump float;
uniform mat3 m3;
uniform mat4 n4;
void main() {
    vec4 u = c;
    vec4 a = u; if ((n4 * u).x > normalize(m3 * u.xyz).y) a = w;
    o = a;
    gl_Position = pos;
}
