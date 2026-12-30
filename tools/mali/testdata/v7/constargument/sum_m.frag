// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying vec4 u;
vec3 f(vec3 p) {
    return p.zyz * u.x;
}
void main() {
    gl_FragColor = f(vec4(0.25, 1.5, -0.75, 2.0).zyx).yyxx + vec4(0.25, 1.5, -0.75, 2.0);
}
