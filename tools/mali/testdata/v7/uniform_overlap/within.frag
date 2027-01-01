// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision highp float;
varying highp vec4 v;
uniform sampler2D s;
uniform vec4 a;
uniform vec4 b;
void main() {
    vec4 c;
    if (v.x > 0.5) c = texture2D(s, v.xy) * a + b;
    else c = texture2D(s, a.zw);
    gl_FragColor = c;
}
