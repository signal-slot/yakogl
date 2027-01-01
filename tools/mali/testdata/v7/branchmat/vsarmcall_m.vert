// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
attribute vec4 pos;
attribute highp vec4 c;
varying mediump vec4 o;
precision mediump float;
uniform mat4 m4;
uniform bool q;
vec4 pick(vec4 a) { return q ? m4 * a : a; }
void main() {
    vec4 u = c;
    vec4 a = pick(u);
    o = a;
    gl_Position = pos;
}
