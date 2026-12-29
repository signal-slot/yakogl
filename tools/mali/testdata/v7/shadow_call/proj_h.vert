#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
in highp vec4 a_pos;
out highp vec4 v;
void main() {
    gl_Position = a_pos;
    v = a_pos.yzwx * 0.5 + 0.25;
}
