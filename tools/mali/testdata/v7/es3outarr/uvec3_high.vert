#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
in highp vec4 a_position;
in highp uvec3 in0;
flat out highp uvec3 v0;
in highp uvec3 in1;
flat out highp uvec3 v1;
in highp uvec3 in2;
flat out highp uvec3 v2;
void main() {
    gl_Position = a_position;
    v0 = in0;
    v1 = in1;
    v2 = in2;
}
