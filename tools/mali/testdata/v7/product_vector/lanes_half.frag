// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying highp vec4 u;
varying mediump vec4 w;
uniform highp mat3 m;
uniform float k;
uniform vec4 c4;
void main() {
    gl_FragColor = vec4(m * (w * k).zyx, 1.0);
}
