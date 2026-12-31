// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying highp vec4 u;
varying mediump vec4 w;
uniform sampler2D s;
uniform mat3 m3;
uniform bool q;
void main() {
    gl_FragColor = vec4(q || texture2D(s, u.xy).x > (m3 * w.xyz).y);
}
