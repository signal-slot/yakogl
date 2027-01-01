// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
attribute highp vec4 a_position;
attribute highp vec4 a_v;
varying highp vec4 o;
uniform sampler2D s;
uniform float k;
uniform vec4 r;
void main() {
    vec4 c;
    if (a_v.x > 0.5) c = texture2D(s, r.xy) * k; else c = r;
    gl_Position = a_position;
    o = c;
}
