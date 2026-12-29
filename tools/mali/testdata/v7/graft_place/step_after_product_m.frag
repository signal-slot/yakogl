// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying vec4 v;
uniform vec4 u;
void main() {
    gl_FragColor = vec4(v.x * u.x + step(u.y, v.y));
}
