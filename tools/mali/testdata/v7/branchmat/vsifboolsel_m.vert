// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
attribute vec4 pos;
attribute highp vec4 c;
attribute mediump vec4 w;
varying mediump vec4 o;
precision mediump float;
uniform mat4 m4;
uniform vec4 r;
void main() {
    vec4 u = c;
    bool b = (m4 * u).x > 0.5; vec4 a = b ? w : r;
    o = a;
    gl_Position = pos;
}
