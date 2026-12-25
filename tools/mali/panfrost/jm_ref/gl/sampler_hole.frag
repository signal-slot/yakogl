// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
uniform sampler2D u_var0[3];
varying vec4 v_col;
void main() {
    gl_FragColor = v_col * texture2D(u_var0[1], v_col.xy);
}
