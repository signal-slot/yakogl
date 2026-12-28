// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying vec4 v;
uniform vec4 u;
uniform sampler2D s;
void main() {
    vec4 c = v;
    if (!any(lessThan(c.xy, u.xy))) c.x = 0.0;
    gl_FragColor = c;
}
