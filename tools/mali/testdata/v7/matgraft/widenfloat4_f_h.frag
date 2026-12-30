// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision highp float;
varying float a;
uniform mat4 m4;
void main() {
    vec4 w = vec4(a);
    gl_FragColor = m4 * w;
}
