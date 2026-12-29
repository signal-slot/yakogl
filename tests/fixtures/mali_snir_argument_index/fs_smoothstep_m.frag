// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying highp vec4 v_h;
uniform vec4 u[8];
uniform mediump int i, j;
void main() {
    gl_FragColor = vec4(smoothstep(0.0, u[i].x, v_h.x));
}
