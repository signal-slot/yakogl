// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying vec4 v;
uniform vec4 u;
vec4 f(vec3 p) {
    return v / p.y;
}
void main() {
    gl_FragColor = f(vec3(0.25, 4.0, 7.0));
}
