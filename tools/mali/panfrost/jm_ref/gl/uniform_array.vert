// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
attribute vec4 pos;
attribute vec4 col;
uniform mat4 mvp;
uniform float offs[4];
uniform int idx;
uniform vec2 scale;
varying vec4 v_col;
void main() {
    gl_Position = mvp * pos + vec4(offs[idx]);
    v_col = col * vec4(scale, scale);
}
