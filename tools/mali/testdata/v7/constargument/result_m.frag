// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying vec4 u;
vec2 f(vec2 p) {
    vec2 t = p.yx * u.x;
    return t + vec3(0.25, 4.0, 7.0).yz;
}
void main() {
    gl_FragColor = vec4(f(vec3(0.25, 4.0, 7.0).zy).xyx * vec3(0.25, 4.0, 7.0), 1.0);
}
