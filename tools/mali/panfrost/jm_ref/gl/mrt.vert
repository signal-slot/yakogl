#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
in vec4 pos;
in vec4 col;
out vec4 v_col;
void main() {
    gl_Position = pos;
    v_col = col;
}
