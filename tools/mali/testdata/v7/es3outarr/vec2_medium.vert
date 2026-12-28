#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
in highp vec4 a_position;
in mediump vec2 in0;
smooth out mediump vec2 v0;
in mediump vec2 in1;
smooth out mediump vec2 v1;
in mediump vec2 in2;
smooth out mediump vec2 v2;
void main() {
    gl_Position = a_position;
    v0 = in0;
    v1 = in1;
    v2 = in2;
}
