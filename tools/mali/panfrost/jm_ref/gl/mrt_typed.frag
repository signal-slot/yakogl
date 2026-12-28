#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision highp float;
precision highp int;
in vec4 v_col;
layout(location = 0) out mediump ivec4 o0;
layout(location = 1) out highp uvec2 o1;
layout(location = 2) out vec4 o2;
layout(location = 3) out highp int o3;
void main() {
    o0 = ivec4(v_col * 100.0);
    o1 = uvec2(v_col.xy * 1000.0);
    o2 = v_col;
    o3 = int(v_col.z * 1000.0);
}
