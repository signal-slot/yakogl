// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: The Khronos Group Inc.
// dEQP-GLES2.functional.shaders.builtin_variable.fragcoord_xyz (VK-GL-CTS es2fShaderBuiltinVarTests.cpp)
uniform mediump vec3 u_scale;
void main (void)
{
    gl_FragColor = vec4(gl_FragCoord.xyz*u_scale, 1.0);
}
