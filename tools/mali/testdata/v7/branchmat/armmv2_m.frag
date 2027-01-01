// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying highp vec4 u;
varying mediump vec4 w;
uniform mat2 m2;
uniform bool q;
void main() {
    vec2 a = q ? m2 * u.xy : w.xy;
    gl_FragColor = vec4(a, 0.0, 1.0);
}
