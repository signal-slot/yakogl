// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
uniform sampler2D a;
uniform sampler2D b;
uniform sampler2D c;
uniform sampler2D d;
varying vec4 v_col;
void main() {
    gl_FragColor = texture2D(a, v_col.xy) + texture2D(b, v_col.xy) + texture2D(c, v_col.xy) + texture2D(d, v_col.xy);
}
