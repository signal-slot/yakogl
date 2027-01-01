// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision highp float;
varying highp vec4 v;
uniform sampler2D s;
uniform float k;
uniform vec4 r;
void main() {
    vec4 c = v;
    for (int i = 0; i < 9; i++) {
        if (c.x > v.y) break;
        c += texture2D(s, r.xy + c.xy) * k;
    }
    c *= r;
    gl_FragColor = c;
}
