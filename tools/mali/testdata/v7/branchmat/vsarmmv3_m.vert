// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
attribute vec4 pos;
attribute highp vec4 c;
attribute mediump vec4 w;
varying mediump vec4 o;
precision mediump float;
uniform mat3 m3;
uniform bool q;
void main() {
    vec4 u = c;
    vec3 a = q ? m3 * u.xyz : w.xyz;
    o = vec4(a, 1.0);
    gl_Position = pos;
}
