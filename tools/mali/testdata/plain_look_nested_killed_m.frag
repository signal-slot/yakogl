// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying vec4 v;
uniform vec4 u;
uniform sampler2D s;
void main() {
    vec2 q = v.xy;
    q *= u.xy;
    vec2 p = q * 2.0;
    vec4 c = texture2D(s, p);
    q += v.zw;
    gl_FragColor = c + q.xyxy;
}
