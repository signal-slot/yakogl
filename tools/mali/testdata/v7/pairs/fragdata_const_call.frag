// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// gl_FragData at a constant expression of a built-in
varying mediump vec4 v_color;
void main (void)
{
    gl_FragData[int(min(0.0, 1.0))] = v_color;
}
