// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying vec4 v;
uniform vec4 u;
uniform sampler2D s;
vec4 look(sampler2D t, vec2 p) {
    return texture2D(t, p);
}
void main() {
    gl_FragColor = look(s, v.xy * u.xy) + look(s, v.zw);
}
