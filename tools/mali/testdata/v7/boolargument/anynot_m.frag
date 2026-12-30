// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying vec4 u;
uniform bool q;
void main() {
    float r = float(u.x < 0.5);
    gl_FragColor = vec4(any(not(bvec4(r))));
}
