// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying highp vec4 v_h;
uniform vec4 u[8];
uniform mediump int i, j;
void main() {
    gl_FragColor = v_h;
    if (v_h.w > 0.0) {
        gl_FragColor = vec4(faceforward(u[i].xyz, v_h.xyz, u[j].xyz), 1.0);
    }
}
