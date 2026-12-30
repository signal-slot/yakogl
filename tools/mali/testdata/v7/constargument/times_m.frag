// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
uniform mat3 m;
vec3 f(vec2 p) {
    return m * p.xxy;
}
void main() {
    gl_FragColor = vec4(f(vec3(0.25, 4.0, 7.0).zy) * vec3(0.25, 4.0, 7.0), 1.0);
}
