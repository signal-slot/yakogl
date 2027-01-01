// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying highp vec4 u;
uniform mat4 m4;
void main() {
    bool b = u.x < 0.0 && dot(m4 * u, u) > 0.5;
    gl_FragColor = vec4(b);
}
