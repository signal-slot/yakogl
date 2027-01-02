// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision highp float;
varying highp vec4 u;
varying mediump vec4 w;
uniform sampler2D s;
uniform mat4 m;
uniform mat4 m2;
uniform float k;
void main() {
    gl_FragColor = smoothstep(w, vec4(1.0), (m * u) * k);
}
