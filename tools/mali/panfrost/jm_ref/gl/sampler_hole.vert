// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// dEQP-GLES2.functional.uniform_api.random.32's form: element 1 of a
// sampler array read, element 0 not
attribute vec4 pos;
attribute vec4 col;
uniform sampler2D u_var0[3];
varying vec4 v_col;
void main() {
    gl_Position = pos;
    v_col = col * texture2D(u_var0[1], vec2(0.0));
}
