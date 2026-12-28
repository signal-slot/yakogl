#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
in vec4 v_col;
layout(location = 1) out vec4 o[2];
void main() {
    o[0] = v_col;
    o[1] = v_col.bgra;
}
