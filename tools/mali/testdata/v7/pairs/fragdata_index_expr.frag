// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// gl_FragData at an expression of a uniform, under an if
varying mediump vec4 v_color;
uniform mediump int u_index;
void main (void)
{
    if (v_color.x > 0.5)
        gl_FragData[u_index - 1] = v_color;
    else
        gl_FragData[u_index] = v_color.wzyx;
}
