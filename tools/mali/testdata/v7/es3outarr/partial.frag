#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
smooth in highp vec4 v0;
smooth in highp vec4 v1;
smooth in highp vec4 v2;
layout(location = 0) out highp vec4 o[3];
void main() {
    o[0] = v0;
    o[1].xy = v1.xy;
    o[1].zw = v2.xy;
    o[2] = v2;
    o[2].w *= v1.w;
}
