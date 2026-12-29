// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
uniform sampler2D tex;
varying vec4 v_col;
void main() {
    gl_FragColor = texture2D(tex, v_col.xy) * v_col;
}
