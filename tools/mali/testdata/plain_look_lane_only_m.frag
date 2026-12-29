// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying vec4 v;
uniform vec4 u;
uniform sampler2D s;
uniform int i;
void main() {
    vec4 c = texture2D(s, vec2(v[i], u.x));
    gl_FragColor = c * u;
}
