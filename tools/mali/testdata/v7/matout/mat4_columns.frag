// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying mat4 v_m;
void main() {
    gl_FragColor = v_m[0] * v_m[1] + v_m[2] * v_m[3];
}
