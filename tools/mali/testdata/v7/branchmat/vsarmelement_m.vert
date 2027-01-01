// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
attribute vec4 pos;
attribute highp vec4 c;
attribute mediump vec4 w;
varying mediump vec4 o;
precision mediump float;
uniform vec4 un[4];
uniform int n;
uniform bool q;
void main() {
    vec4 u = c;
    vec4 a = q ? w : un[n + 1];
    o = a;
    gl_Position = pos;
}
