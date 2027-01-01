#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
in vec4 pos;
in mat3x4 m;
in vec4 c;
out mediump vec4 z;
void main() {
    vec4 a = m * c.xyz;
    z = a;
    gl_Position = pos;
}
