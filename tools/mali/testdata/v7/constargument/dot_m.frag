// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
uniform vec4 u;
vec4 f(vec3 p) {
    return dot(vec4(0.25, 1.5, -0.75, 2.0), u) * p.xxzz;
}
void main() {
    gl_FragColor = f(vec4(0.25, 1.5, -0.75, 2.0).xzw);
}
