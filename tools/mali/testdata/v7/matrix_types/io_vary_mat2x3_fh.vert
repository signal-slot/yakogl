#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
in vec4 pos;
in mat2x3 m;
in vec4 c;
out highp mat2x3 vm;
out vec4 u;
void main() {
    vm = m;
    u = c;
    gl_Position = pos;
}
