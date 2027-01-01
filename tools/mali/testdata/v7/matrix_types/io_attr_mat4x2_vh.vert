#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
in vec4 pos;
in mat4x2 m;
in vec4 c;
out highp vec4 z;
void main() {
    vec2 a = m * c.xyzw;
    z = vec4(a, 0.0, 1.0);
    gl_Position = pos;
}
