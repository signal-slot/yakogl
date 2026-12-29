// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: The Khronos Group Inc.
// dEQP-GLES2.functional.shaders.builtin_variable.fragcoord_xyz (VK-GL-CTS es2fShaderBuiltinVarTests.cpp)
attribute highp vec4 a_position;
void main (void)
{
    gl_Position = a_position;
}
