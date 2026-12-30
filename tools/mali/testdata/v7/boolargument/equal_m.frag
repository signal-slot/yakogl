// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying vec4 u;
uniform bool q;
void main() {
    float r = step(u.x, 0.5);
    gl_FragColor = vec4(equal(bvec4(r), bvec4(false, true, false, true)));
}
