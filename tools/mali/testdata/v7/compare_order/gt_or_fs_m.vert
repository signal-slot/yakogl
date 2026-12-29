// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
attribute highp vec4 a_position;
varying mediump float v_x;
void main() {
    gl_Position = a_position;
    v_x = a_position.x;
}
