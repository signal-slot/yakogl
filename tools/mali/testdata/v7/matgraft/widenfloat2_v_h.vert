// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision highp float;
attribute float a;
uniform mat2 m2;
void main() {
    vec2 w = vec2(a);
    gl_Position = vec4(m2 * w, 0.0, 1.0);
}
