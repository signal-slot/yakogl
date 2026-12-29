// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying highp vec4 v_h;
uniform vec4 u[8];
uniform mediump int i, j;
void main() {
    float s = 0.0;
    for (int k = 0;
    k < 8;
    k++) { s += distance(v_h.xy, u[k].xy);
    } gl_FragColor = vec4(s);
}
