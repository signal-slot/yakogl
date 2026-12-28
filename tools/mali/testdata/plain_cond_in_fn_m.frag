// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying vec4 v;
uniform vec4 u;
uniform sampler2D s;
float f(vec2 c) {
    if (any(lessThan(c, vec2(0.0))) || any(greaterThan(c, vec2(1.0)))) return 1.0;
    return c.x * u.x;
}
void main() {
    gl_FragColor = v * f(v.xy * u.zw);
}
