// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
attribute highp vec4 a_position;
attribute highp vec4 a_v;
varying highp vec4 v;
void main() {
    gl_Position = a_position;
    v = a_v;
}
