#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
in vec4 v_col;
layout(location = 0) out vec4 o0;
layout(location = 2) out vec4 o2;
void main() {
    if (v_col.r > 0.5) discard;
    o0 = v_col;
    o2 = v_col.gbra;
}
