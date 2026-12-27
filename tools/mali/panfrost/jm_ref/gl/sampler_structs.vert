// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// an array of structures of samplers: this stage reads element 1's b, the
// other element 0's a, so both have the array at two elements
precision mediump float;
struct S {
    samplerCube a;
    sampler2D b;
};
attribute vec4 pos;
attribute vec4 col;
uniform S u_s[3];
varying vec4 v_col;
void main() {
    gl_Position = pos;
    v_col = col * texture2D(u_s[1].b, vec2(0.0));
}
