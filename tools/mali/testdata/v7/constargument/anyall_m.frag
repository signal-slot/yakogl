// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying vec4 u;
float f(bvec3 p) {
    return any(p) && u.x < 0.5 ? 1.0 : 0.25;
}
void main() {
    gl_FragColor = u * f(bvec3(true, false, true));
}
