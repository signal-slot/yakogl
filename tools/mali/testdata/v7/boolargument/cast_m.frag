// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying vec4 u;
uniform float k;
uniform int n;
uniform bool q;
void main() {
    gl_FragColor = vec4(not(bvec4(k)));
}
