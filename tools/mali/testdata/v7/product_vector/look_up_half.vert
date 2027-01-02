// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
attribute vec4 pos;
attribute vec4 c;
attribute vec4 d;
varying highp vec4 u;
varying mediump vec4 w;
void main() {
    u = c;
    w = d;
    gl_Position = pos;
}
