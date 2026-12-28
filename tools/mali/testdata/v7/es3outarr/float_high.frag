#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
smooth in highp float v0;
smooth in highp float v1;
smooth in highp float v2;
layout(location = 0) out highp float o[3];
void main() {
    o[0] = v0;
    o[1] = v1;
    o[2] = v2;
}
