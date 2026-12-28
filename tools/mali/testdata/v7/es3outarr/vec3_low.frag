#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
smooth in lowp vec3 v0;
smooth in lowp vec3 v1;
smooth in lowp vec3 v2;
layout(location = 0) out lowp vec3 o[3];
void main() {
    o[0] = v0;
    o[1] = v1;
    o[2] = v2;
}
