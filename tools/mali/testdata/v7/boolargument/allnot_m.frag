// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying vec4 u;
uniform bool q;
void main() {
    float r = u.x < 0.5 ? 1.0 : 0.0;
    gl_FragColor = vec4(all(not(bvec4(r))));
}
