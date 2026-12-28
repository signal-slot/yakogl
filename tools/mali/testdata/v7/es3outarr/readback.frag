#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
smooth in mediump vec4 v0;
smooth in mediump vec4 v1;
smooth in mediump vec4 v2;
layout(location = 0) out mediump vec4 o[3];
void main() {
    o[0] = v0;
    o[1] = o[0] * v1;
    o[2] = o[1] + v2;
}
