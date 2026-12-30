// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
attribute float a;
uniform mat4 m4;
void main() {
    vec4 w = vec4(a);
    gl_Position = m4 * w;
}
