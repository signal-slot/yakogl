// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision highp float;
varying highp vec4 u;
varying mediump vec4 w;
uniform samplerCube sc;
uniform mat3 m;
uniform float k;
void main() {
    gl_FragColor = vec4(m * textureCube(sc, u.xyz).rgb, 1.0);
}
