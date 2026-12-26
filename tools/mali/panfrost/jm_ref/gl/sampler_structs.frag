// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
struct S {
    samplerCube a;
    sampler2D b;
};
uniform S u_s[3];
varying vec4 v_col;
vec4 look(S s[3]) {
    return textureCube(s[0].a, v_col.xyz);
}
void main() {
    gl_FragColor = v_col * look(u_s);
}
