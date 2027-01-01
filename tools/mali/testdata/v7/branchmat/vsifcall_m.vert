// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
attribute vec4 pos;
attribute highp vec4 c;
attribute mediump vec4 w;
varying mediump vec4 o;
precision mediump float;
uniform mat4 m4;
vec4 mulf(vec4 a) { return m4 * a; }
void main() {
    vec4 u = c;
    vec4 a = u; if (mulf(u).x > 0.5) a = w;
    o = a;
    gl_Position = pos;
}
