#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
in vec4 a_pos;
in vec4 a_col;
out vec4 v_col;
void main() {
    gl_Position = a_pos;
    v_col = a_col;
}
