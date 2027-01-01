// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying highp vec4 u;
uniform mat4 m4;
uniform bool q;
vec4 pick(vec4 a) { return q ? m4 * a : a; }
void main() {
    vec4 a = pick(u);
    gl_FragColor = a;
}
