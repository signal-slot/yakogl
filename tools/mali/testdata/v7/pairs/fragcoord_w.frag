// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: The Khronos Group Inc.
// dEQP-GLES2.functional.shaders.builtin_variable.fragcoord_w (VK-GL-CTS es2fShaderBuiltinVarTests.cpp)
void main (void)
{
    gl_FragColor = vec4(0.0, 1.0/gl_FragCoord.w - 1.0, 0.0, 1.0);
}
