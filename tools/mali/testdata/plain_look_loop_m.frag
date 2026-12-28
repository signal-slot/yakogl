// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying vec4 v;
uniform vec4 u;
uniform sampler2D s;
void main() {
    vec4 c = vec4(0.0);
    for (int k = 0; k < 4; ++k) {
        vec2 p = v.xy + float(k) * u.xy;
        vec4 t = texture2D(s, p);
        c += t * u.z;
    }
    gl_FragColor = c;
}
