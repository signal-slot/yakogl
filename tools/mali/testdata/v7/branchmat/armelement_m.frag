// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying highp vec4 u;
varying mediump vec4 w;
uniform vec4 un[4];
uniform int n;
uniform bool q;
void main() {
    vec4 a = q ? w : un[n + 1];
    gl_FragColor = a;
}
