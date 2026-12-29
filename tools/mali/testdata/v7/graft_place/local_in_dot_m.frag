// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying vec4 v;
uniform vec4 u;
float f(float x) {
    return x * x + 0.5;
}
void main() {
    vec3 b = v.xyz * u.xyz;
    gl_FragColor = vec4(dot(b, vec3(f(v.y))));
}
