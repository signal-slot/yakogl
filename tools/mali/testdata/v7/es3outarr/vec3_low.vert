#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
in highp vec4 a_position;
in lowp vec3 in0;
smooth out lowp vec3 v0;
in lowp vec3 in1;
smooth out lowp vec3 v1;
in lowp vec3 in2;
smooth out lowp vec3 v2;
void main() {
    gl_Position = a_position;
    v0 = in0;
    v1 = in1;
    v2 = in2;
}
