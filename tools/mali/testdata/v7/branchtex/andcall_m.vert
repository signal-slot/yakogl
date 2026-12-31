// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
attribute vec4 pos;
attribute vec4 c;
varying mediump vec4 v;
void main() {
    v = c;
    gl_Position = pos;
}
