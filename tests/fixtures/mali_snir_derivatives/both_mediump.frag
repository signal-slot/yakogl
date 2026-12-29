// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#extension GL_OES_standard_derivatives : require
precision mediump float;
varying mediump vec4 v;
void main()
{
    gl_FragColor = vec4(dFdx(v.x), abs(dFdx(v.x)), dFdy(v.y), abs(dFdy(v.y)));
}
