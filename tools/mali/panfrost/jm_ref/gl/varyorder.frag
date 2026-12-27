// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// gl_test case 209 (varyorder): the vertex shader's varyings declared in
// the reverse order.
precision highp float;
varying vec4 v_b;
varying vec2 v_uv;
varying vec4 v_a;
void main() {
    gl_FragColor = v_a * vec4(v_uv, 1.0, 1.0) + v_b;
}
