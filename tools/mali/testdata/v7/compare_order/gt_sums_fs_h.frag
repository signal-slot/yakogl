// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision highp float;
varying mediump float v_x;
uniform highp vec4 ua;
uniform highp vec4 ub;
uniform highp float n;
uniform highp float m;
uniform highp float p;
uniform int k;
uniform highp float w;
void main() {
    if (int(n) + int(m) > int(p) + int(n))
        gl_FragColor = ua;
    else
        gl_FragColor = ub;
    gl_FragColor.x += v_x;
}
