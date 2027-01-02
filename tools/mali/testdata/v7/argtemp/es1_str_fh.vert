// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
attribute vec4 pos;
attribute highp vec4 w;
varying highp vec4 d;
void main() {
    d = w;
    gl_Position = pos;
}
