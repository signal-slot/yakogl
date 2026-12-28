// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
attribute highp vec4 a_pos;
varying mediump vec4 v_c;
uniform mediump vec4 u[4];
mediump vec4 shade(mediump vec3 n) { if (n.z < 0.0) return vec4(0.0); return vec4(n * 0.5 + 0.5, 1.0); }
void main() {
    gl_Position = a_pos;
    v_c = u[0];
    if (a_pos.w < 0.1) return;
    mediump vec4 c = shade(a_pos.xyz);
    if (c.x > 0.9) { v_c = c; return; }
    v_c = c * u[1];
}
