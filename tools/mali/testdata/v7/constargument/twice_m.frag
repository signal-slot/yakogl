// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying vec4 u;
vec2 f(vec2 p, vec2 r) {
    return p * u.x + r.yx * u.y;
}
void main() {
    gl_FragColor = vec4(f(vec3(0.25, 4.0, 7.0).yz, vec3(0.25, 4.0, 7.0).zy), f(vec3(0.25, 4.0, 7.0).xy, vec3(0.25, 4.0, 7.0).yz));
}
