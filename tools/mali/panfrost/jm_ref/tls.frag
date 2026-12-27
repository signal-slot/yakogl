// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying vec4 v_col;
void main() {
    vec4 a[64];
    for (int i = 0; i < 64; i++)
        a[i] = v_col * float(i);
    gl_FragColor = a[int(v_col.x * 63.0)];
}
