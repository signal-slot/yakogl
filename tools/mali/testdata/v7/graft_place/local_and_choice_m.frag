// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying vec4 v;
uniform vec4 u;
void main() {
    float b = v.x * u.x;
    gl_FragColor = vec4(b + (v.y > 0.5 ? v.z * v.z : u.w * v.w));
}
