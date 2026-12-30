// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
uniform vec4 u;
vec3 f(vec2 p) {
    return smoothstep(vec3(-1.0), p.xxy + 2.0, vec3(0.25, 4.0, 7.0) * u.x);
}
void main() {
    gl_FragColor = vec4(f(vec3(0.25, 4.0, 7.0).xz), 1.0);
}
