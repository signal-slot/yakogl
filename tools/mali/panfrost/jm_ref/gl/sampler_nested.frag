// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// samplers in nested arrays: Mesa's indices are c 0, t[i].a[j]
// 1 + 2 * i + j, t[i].b 5 + i; the leaves' units (gl_ref.py) follow the
// declaration depth first (t[0].b is unit 3, t[1].a[0] unit 4), and a
// cube map's descriptor shows a b standing where an a belongs
precision mediump float;
struct T {
    sampler2D a[2];
    samplerCube b;
};
struct S {
    sampler2D c;
    T t[2];
};
uniform S u_s;
varying vec4 v_col;
void main() {
    gl_FragColor = v_col * texture2D(u_s.t[1].a[0], v_col.xy) + textureCube(u_s.t[0].b, v_col.xyz);
}
