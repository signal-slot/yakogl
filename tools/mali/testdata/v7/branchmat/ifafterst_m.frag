// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying highp vec4 u;
varying mediump vec4 w;
uniform mat4 m4;
uniform float k;
void main() {
    vec4 a = u; a.x = k; if ((m4 * a).x > a.x) a = w;
    gl_FragColor = a;
}
