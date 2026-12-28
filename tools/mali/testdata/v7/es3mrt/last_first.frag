#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
in vec4 v_col;
layout(location = 3) out vec4 o3;
layout(location = 0) out vec4 o0;
void main() {
    o3 = v_col.bgra;
    o0 = v_col;
}
