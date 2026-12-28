#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
in vec4 v_col;
layout(location = 0) out vec4 o0;
layout(location = 1) out highp vec4 o1;
layout(location = 2) out vec4 o2;
layout(location = 3) out highp vec4 o3;
uniform highp vec4 u_a;
void main() {
    o0 = v_col;
    o1 = u_a;
    o2 = v_col * 0.5;
    o3 = u_a + v_col;
}
