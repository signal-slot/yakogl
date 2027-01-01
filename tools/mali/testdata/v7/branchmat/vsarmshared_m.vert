// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
attribute vec4 pos;
attribute highp vec4 c;
attribute mediump vec4 w;
varying mediump vec4 o;
precision mediump float;
uniform mat4 m4;
uniform bool q;
void main() {
    vec4 u = c;
    vec4 t = m4 * u; vec4 a = q ? t : w;
    o = a + t;
    gl_Position = pos;
}
