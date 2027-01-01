// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
attribute vec4 pos;
attribute highp vec4 c;
attribute mediump vec4 w;
varying mediump vec4 o;
precision mediump float;
uniform mat4 m4;
uniform mat4 n4;
uniform float k;
uniform bool q;
void main() {
    vec4 u = c;
    vec4 a = q ? (k > 0.5 ? m4 * u : n4 * w) : w;
    o = a;
    gl_Position = pos;
}
