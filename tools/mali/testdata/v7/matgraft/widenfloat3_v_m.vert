// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
attribute float a;
uniform mat3 m3;
void main() {
    vec3 w = vec3(a);
    gl_Position = vec4(m3 * w, 1.0);
}
