// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying vec4 u;
uniform bool q;
void main() {
    float r = 0.25;
    gl_FragColor = u; if (any(not(bvec4(r)))) gl_FragColor = u.wzyx;
}
