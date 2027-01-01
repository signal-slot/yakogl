#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
in vec4 pos;
in mat2x3 m;
in vec4 c;
out highp vec4 z;
void main() {
    vec3 a = m * c.xy;
    z = vec4(a, 1.0);
    gl_Position = pos;
}
