// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying vec4 v;
uniform vec4 u;
uniform sampler2D s;
const vec2 K = vec2(0.5, 0.25);
void main() {
    gl_FragColor = vec4(mat2(K, K) * v.xy, 0.0, 1.0);
}
