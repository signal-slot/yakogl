// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying vec4 v_col;
void main() {
    gl_FragColor = vec4(gl_PointCoord, 0.0, 1.0) * v_col;
}
