// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying vec4 v_col;
void main() {
    if (v_col.x > 0.5)
        discard;
    gl_FragColor = v_col;
}
