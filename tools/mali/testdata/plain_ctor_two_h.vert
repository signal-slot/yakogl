// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
attribute vec4 a_pos;
attribute vec4 a_v;
varying vec4 v;
void main() {
    v = a_v;
    gl_Position = a_pos;
}
