// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying vec4 v;
uniform vec4 u;
uniform sampler2D s;
void main() {
    vec2 p = v.xy * u.xy;
    vec4 c = texture2D(s, p);
    if (u.w > 0.5) {
        p = v.zw;
        c += texture2D(s, p);
    }
    gl_FragColor = c * p.x;
}
