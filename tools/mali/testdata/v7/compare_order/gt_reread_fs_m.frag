// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying mediump float v_x;
uniform mediump vec4 ua;
uniform mediump vec4 ub;
uniform mediump float n;
uniform mediump float m;
uniform mediump float p;
uniform int k;
uniform highp float w;
void main() {
    if ((w * 1.0) * n * 8.0 > w * m)
        gl_FragColor = ua;
    else
        gl_FragColor = ub;
    gl_FragColor.x += v_x;
}
