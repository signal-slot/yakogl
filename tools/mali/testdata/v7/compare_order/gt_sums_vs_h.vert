// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
attribute highp vec4 a_position;
varying highp vec4 v_c;
uniform highp vec4 ua;
uniform highp vec4 ub;
uniform highp float n;
uniform highp float m;
uniform highp float p;
uniform int k;
uniform highp float w;
void main() {
    gl_Position = a_position;
    if (int(n) + int(m) > int(p) + int(n))
        v_c = ua;
    else
        v_c = ub;
}
