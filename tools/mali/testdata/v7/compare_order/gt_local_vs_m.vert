// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
attribute highp vec4 a_position;
varying mediump vec4 v_c;
uniform mediump vec4 ua;
uniform mediump vec4 ub;
uniform mediump float n;
uniform mediump float m;
uniform mediump float p;
uniform int k;
uniform highp float w;
void main() {
    gl_Position = a_position;
    mediump float q = n * p;
    if (q > q * w)
        v_c = ua;
    else
        v_c = ub;
}
