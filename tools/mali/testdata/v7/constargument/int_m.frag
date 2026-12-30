// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
uniform vec4 u;
float f(int k, ivec2 i) {
    return float(i.y * int(u.x) + k);
}
void main() {
    gl_FragColor = vec4(f(3, ivec3(5, 3, 2).yz), float(int(u.y) + ivec3(5, 3, 2).x), 0.0, 1.0);
}
