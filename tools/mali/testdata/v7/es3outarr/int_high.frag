#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
flat in highp int v0;
flat in highp int v1;
flat in highp int v2;
layout(location = 0) out highp int o[3];
void main() {
    o[0] = v0;
    o[1] = v1;
    o[2] = v2;
}
