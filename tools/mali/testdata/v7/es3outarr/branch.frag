#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
smooth in highp vec4 v0;
smooth in highp vec4 v1;
smooth in highp vec4 v2;
layout(location = 0) out highp vec4 o[3];
void main() {
    o[0] = v0;
    o[1] = v1;
    if (v2.x > 0.5) {
        o[2] = v2;
        o[1] = v0;
    } else {
        o[2] = v1;
    }
}
