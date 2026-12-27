// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: The Khronos Group Inc.
// dEQP-GLES2.functional.shaders.fragdata.valid_dynamic_index, as dEQP logs it
varying mediump vec4 v_color;
varying mediump float v_index;
uniform mediump int u_index;
void main (void)
{
    gl_FragData[int(v_index)] = v_color;
}
