// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
uniform mat3 m;
vec3 f(vec2 p) {
    return p.xyx + vec3(0.25, 4.0, 7.0) * m;
}
void main() {
    gl_FragColor = vec4(f(vec3(0.25, 4.0, 7.0).yz), 1.0);
}
