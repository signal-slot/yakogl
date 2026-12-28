#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
in highp vec4 a_position;
in lowp ivec4 in0;
flat out lowp ivec4 v0;
in lowp ivec4 in1;
flat out lowp ivec4 v1;
in lowp ivec4 in2;
flat out lowp ivec4 v2;
void main() {
    gl_Position = a_position;
    v0 = in0;
    v1 = in1;
    v2 = in2;
}
