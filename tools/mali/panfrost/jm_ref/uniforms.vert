// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
attribute vec4 pos;
attribute vec4 col;
uniform mat4 mvp;
uniform vec4 offs;
varying vec4 v_col;
void main() {
    gl_Position = mvp * pos + offs;
    v_col = col * mvp[int(col.w)];
}
