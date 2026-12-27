// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// gl_FragData[0], then an element at a uniform's index
varying mediump vec4 v_color;
uniform mediump int u_index;
void main (void)
{
    gl_FragData[0] = v_color;
    gl_FragData[u_index] = v_color.wzyx;
}
