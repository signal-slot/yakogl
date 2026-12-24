// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
uniform samplerCube tex;
varying vec4 v_col;
void main() {
    gl_FragColor = textureCube(tex, v_col.xyz);
}
