#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
flat in highp ivec4 v0;
flat in highp ivec4 v1;
flat in highp ivec4 v2;
layout(location = 0) out highp ivec4 o[3];
void main() {
    o[0] = v0;
    o[1] = o[0] + v1;
    o[2].x = v2.y;
    o[2].yzw = v1.xyz;
}
