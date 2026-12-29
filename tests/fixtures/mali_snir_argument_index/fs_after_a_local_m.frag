// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying highp vec4 v_h;
uniform vec4 u[8];
uniform mediump int i, j;
void main() {
    vec4 a = v_h * 2.0;
    float d = distance(a.xy, u[i].xy);
    gl_FragColor = a * d;
}
