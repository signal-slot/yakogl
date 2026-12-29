// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying vec4 v;
uniform vec4 u;
uniform sampler2D s;
void main() {
    vec2 c = v.xy;
    for (int k = 0; k < 8; ++k) {
        if (any(greaterThan(c, u.xy))) break;
        c += u.zw;
    }
    gl_FragColor = c.xyxy;
}
