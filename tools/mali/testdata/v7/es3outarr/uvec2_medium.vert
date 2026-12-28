#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
in highp vec4 a_position;
in mediump uvec2 in0;
flat out mediump uvec2 v0;
in mediump uvec2 in1;
flat out mediump uvec2 v1;
in mediump uvec2 in2;
flat out mediump uvec2 v2;
void main() {
    gl_Position = a_position;
    v0 = in0;
    v1 = in1;
    v2 = in2;
}
