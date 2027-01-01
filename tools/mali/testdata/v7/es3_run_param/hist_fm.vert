#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
in vec4 pos;
in mediump vec4 w;
out mediump vec4 d;
void main() {
    d = w;
    gl_Position = pos;
}
