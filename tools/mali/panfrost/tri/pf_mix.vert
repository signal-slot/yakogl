// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
attribute vec4 pos;
attribute vec4 col;
varying vec3 v_bgr;
varying float v_g;
void main() {
    gl_Position = pos;
    v_bgr = col.bgr;
    v_g = col.g;
}
