// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
attribute vec4 a_pos;
attribute vec4 a_v;
varying mediump vec4 v;
void main()
{
    gl_Position = a_pos;
    v = a_v;
}
