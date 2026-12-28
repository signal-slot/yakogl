#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
in highp vec4 a_position;
in highp float in0;
smooth out highp float v0;
in highp float in1;
smooth out highp float v1;
in highp float in2;
smooth out highp float v2;
void main() {
    gl_Position = a_position;
    v0 = in0;
    v1 = in1;
    v2 = in2;
}
