// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
attribute vec4 a_position;
attribute vec4 a_v;
varying mediump vec4 v;
void main() {
    gl_Position = a_position;
    v = a_v;
}
