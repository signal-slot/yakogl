// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#extension GL_OES_standard_derivatives : require
precision highp float;
varying highp vec4 v;
void main()
{
    gl_FragColor = vec4(dFdy(v.x * v.y), dFdx(-v.z), dFdy(abs(v.w)), 1.0);
}
