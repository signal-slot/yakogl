// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying float a;
uniform mat2 m2;
void main() {
    vec2 w = vec2(a);
    gl_FragColor = vec4(m2 * w, 0.0, 1.0);
}
