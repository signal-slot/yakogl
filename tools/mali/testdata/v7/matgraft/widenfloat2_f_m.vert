// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
attribute vec4 pos;
attribute float q;
varying float a;
void main() {
    a = q;
    gl_Position = pos;
}
