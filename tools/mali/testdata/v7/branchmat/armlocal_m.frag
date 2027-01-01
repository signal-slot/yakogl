// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying highp vec4 u;
varying mediump vec4 w;
uniform mat4 m4;
void main() {
    vec4 a = w; a = u.x < 0.0 ? m4 * a : a;
    gl_FragColor = a;
}
