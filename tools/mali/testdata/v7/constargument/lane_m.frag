// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying vec4 u;
vec3 f(vec3 p) {
    return vec3(0.25, 1.5, -0.75) * p.y;
}
void main() {
    gl_FragColor = vec4(f(vec3(0.25, 1.5, -0.75)), 1.0) * u;
}
