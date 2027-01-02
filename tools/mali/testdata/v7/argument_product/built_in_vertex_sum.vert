// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
attribute vec4 pos;
attribute vec4 c;
attribute vec4 d;
varying highp vec4 u;
uniform mat4 M;
uniform mat4 N;
uniform mat3 m;
uniform mat3 n;
uniform float k;
void main() {
    u = vec4(normalize(vec3(M * c) + vec3(M * c)), 1.0);
    gl_Position = pos;
}
