// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying highp vec4 v;
uniform sampler2D s;
uniform float k;
uniform highp vec4 r;
uniform vec3 h;
uniform vec2 g;
void main() {
    vec4 c;
    if (v.x > 0.5) c = texture2D(s, r.xy) * k;
    else c = r + vec4(h, 1.0);
    if (v.y > 0.5) c += texture2D(s, g) * vec4(h, k);
    gl_FragColor = c;
}
