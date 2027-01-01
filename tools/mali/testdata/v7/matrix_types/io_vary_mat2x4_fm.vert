#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
in vec4 pos;
in mat2x4 m;
in vec4 c;
out mediump mat2x4 vm;
out vec4 u;
void main() {
    vm = m;
    u = c;
    gl_Position = pos;
}
