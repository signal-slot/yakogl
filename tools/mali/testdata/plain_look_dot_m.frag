// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying vec4 v;
uniform vec4 u;
uniform sampler2D s;
float luma(vec2 o) {
    return dot(texture2D(s, v.xy + o * u.xy).rgb, vec3(0.299, 0.587, 0.114));
}
void main() {
    float a = luma(vec2(-1.0, 1.0)), b = luma(vec2(1.0, 0.0));
    gl_FragColor = vec4(a - b, a + 2.0 * b, a, 1.0);
}
