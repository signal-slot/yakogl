#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision highp float;
precision highp int;
in vec4 a_pos;
in vec4 a_v;
out vec4 v_v;
void main() {
    gl_Position = a_pos;
    v_v = a_v;
}
