// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision highp float;
varying highp vec4 v;
uniform sampler2D s;
uniform float k;
uniform vec4 a[3];
void main() {
    vec4 c;
    if (v.x > 0.5) c = texture2D(s, a[0].xy) * k;
    else c = a[0] + a[2] * a[1].x;
    gl_FragColor = c;
}
