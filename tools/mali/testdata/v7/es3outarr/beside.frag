#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
smooth in highp vec4 v0;
smooth in highp vec4 v1;
smooth in highp vec4 v2;
layout(location = 0) out highp vec4 o[2];
layout(location = 3) out highp ivec2 c;
void main() {
    o[0] = v0;
    o[1] = v1;
    c = ivec2(v2.xy);
}
