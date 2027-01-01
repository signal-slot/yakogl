// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision highp float;
varying highp vec4 v;
uniform sampler2D s;
uniform vec2 a;
uniform vec2 b;
uniform vec2 e;
uniform vec2 f;
void main() {
    vec4 c;
    if (v.x > 0.5) c = texture2D(s, v.xy) * vec4(a, b);
    else if (v.y > 0.5) c = texture2D(s, v.zw) * vec4(b, e);
    else c = texture2D(s, v.yx) * vec4(e, f);
    gl_FragColor = c;
}
