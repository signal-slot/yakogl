// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
attribute vec4 pos;
attribute vec4 c;
attribute vec4 d;
uniform float k;
uniform mat4 m;
uniform mat4 m1;
uniform mat3 nm;
uniform vec3 d3;
varying highp vec4 u;
varying mediump vec4 w;
void main() {
    w = d;
    float d = clamp(dot(normalize(nm * c.xyz), d3), 0.0, 1.0);
    u = c * d;
    gl_Position = m * pos;
}
