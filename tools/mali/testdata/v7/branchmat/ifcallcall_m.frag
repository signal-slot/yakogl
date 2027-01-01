// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying highp vec4 u;
varying mediump vec4 w;
uniform mat4 m4;
void main() {
    vec4 a = u; if (dot(vec2(u.x, w.y), u.zw) + length(u.xy) > (m4 * u).x) a = w;
    gl_FragColor = a;
}
