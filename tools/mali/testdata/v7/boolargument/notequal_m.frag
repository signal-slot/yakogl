// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying vec4 u;
uniform bool q;
void main() {
    float r = float(q);
    gl_FragColor = vec4(notEqual(bvec4(r), bvec4(false, true, false, true)));
}
