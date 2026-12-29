// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying vec4 v;
uniform vec4 u;
void main() {
    float r = v.x * u.x;
    float l = step(0.5, v.y);
    float a = r + 0.15 * l;
    gl_FragColor = vec4(a, a * u.w, 1.0, 1.0);
}
