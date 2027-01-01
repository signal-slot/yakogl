// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying highp vec4 u;
uniform mat4 m4;
void main() {
    vec4 a = u; if ((m4 * u).x > 0.5) discard;
    gl_FragColor = a;
}
