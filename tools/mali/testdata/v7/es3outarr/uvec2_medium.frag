#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
flat in mediump uvec2 v0;
flat in mediump uvec2 v1;
flat in mediump uvec2 v2;
layout(location = 0) out mediump uvec2 o[3];
void main() {
    o[0] = v0;
    o[1] = v1;
    o[2] = v2;
}
