// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
attribute vec4 pos;
attribute vec4 col;
uniform sampler2D vtex;
varying vec4 v_col;
void main() {
    gl_Position = pos + texture2DLod(vtex, col.xy, 0.0);
    v_col = col;
}
