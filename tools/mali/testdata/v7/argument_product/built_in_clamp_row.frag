// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision highp float;
varying highp vec4 u;
varying mediump vec4 w;
uniform mat4 m;
uniform float k;
void main() {
    gl_FragColor = clamp(u * m, 0.0, 1.0);
}
