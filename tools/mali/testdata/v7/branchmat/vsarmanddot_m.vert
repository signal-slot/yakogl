// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
attribute vec4 pos;
attribute highp vec4 c;
varying mediump vec4 o;
precision mediump float;
uniform mat4 m4;
void main() {
    vec4 u = c;
    bool b = u.x < 0.0 && dot(m4 * u, u) > 0.5;
    o = vec4(b);
    gl_Position = pos;
}
