// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#extension GL_OES_standard_derivatives : require
precision mediump float;
varying mediump vec4 v;
void main()
{
    gl_FragColor = vec4(length(dFdx(v.xy)), dFdy(v.z), 0.0, 1.0);
}
