// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying vec4 u;
vec3 f(vec3 p, float k) {
    return vec3(1.0);
}
void main() {
    gl_FragColor = vec4(f(u.xyz, 1.0), 1.0) + u;
}
