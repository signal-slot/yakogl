// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying vec4 v;
uniform vec4 u;
uniform sampler2D s;
uniform int i;
void main() {
    vec2 p = v.xy * u.xy;
    vec4 c = texture2D(s, vec2(v[i], p.x));
    gl_FragColor = c * p.y;
}
