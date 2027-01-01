// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
attribute vec4 pos;
attribute highp vec4 c;
attribute mediump vec4 w;
varying mediump vec4 o;
precision mediump float;
uniform mat4 m4;
uniform float k;
void main() {
    vec4 u = c;
    vec4 a = u; a.x = k; if ((m4 * a).x > a.x) a = w;
    o = a;
    gl_Position = pos;
}
