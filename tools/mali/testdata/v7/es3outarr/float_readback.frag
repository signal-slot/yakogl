#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
smooth in mediump vec4 v0;
smooth in mediump vec4 v1;
smooth in mediump vec4 v2;
layout(location = 2) out mediump vec2 p;
layout(location = 0) out mediump float o[2];
void main() {
    o[0] = v0.x;
    o[1] = v1.y;
    p = v2.xy;
    o[1] = o[0] * v1.z + o[1];
}
