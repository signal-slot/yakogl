// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying vec4 v;
uniform vec4 u;
uniform sampler2D s;
void main() {
    if (any(lessThan(vec2(v), vec2(u)))) gl_FragColor = u;
    else gl_FragColor = v;
}
