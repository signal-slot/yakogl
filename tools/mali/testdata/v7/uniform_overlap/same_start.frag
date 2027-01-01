// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision highp float;
varying highp vec4 v;
uniform sampler2D s;
uniform float k;
uniform vec4 r;
uniform vec4 z;
void main() {
    vec4 c;
    if (v.x > 0.5) c = texture2D(s, r.xy) * k;
    else if (v.y > 0.5) c = k * r;
    else c = r + z;
    gl_FragColor = c;
}
