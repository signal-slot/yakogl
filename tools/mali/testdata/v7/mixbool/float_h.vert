#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
in vec4 pos;
in vec4 c;
in vec4 e;
out highp vec4 u;
out mediump vec4 w;
void main() {
    u = c;
    w = e;
    gl_Position = pos;
}
