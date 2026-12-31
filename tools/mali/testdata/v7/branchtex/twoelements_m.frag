// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying highp vec4 u;
varying mediump vec4 w;
uniform sampler2D s[2];
uniform float k;
uniform int n;
uniform bool q;
void main() {
    
    gl_FragColor = q ? texture2D(s[1], u.xy) : texture2D(s[0], w.xy);
}
