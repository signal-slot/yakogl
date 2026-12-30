// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying vec4 u;
vec3 f(vec3 p, bool b) {
    return b ? p : u.xyz;
}
void main() {
    gl_FragColor = vec4(f(vec3(0.25, 1.5, -0.75), true), 1.0);
}
