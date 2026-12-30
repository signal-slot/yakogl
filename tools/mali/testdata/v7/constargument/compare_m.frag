// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying vec4 u;
vec2 f(vec3 p) {
    return vec2(lessThan(u.xyz, p).xz);
}
void main() {
    gl_FragColor = vec4(f(vec3(0.25, 1.5, 0.75)), u.xy);
}
