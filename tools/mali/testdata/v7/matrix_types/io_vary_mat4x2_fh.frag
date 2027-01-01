#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision highp float;
in highp mat4x2 vm;
in vec4 u;
out vec4 o;
void main() {
    vec2 a = vm * u.xyzw;
    o = vec4(a, 0.0, 1.0);
}
