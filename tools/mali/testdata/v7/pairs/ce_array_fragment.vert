#version 100
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: The Khronos Group Inc.
// dEQP-GLES2.functional.shaders.constant_expressions.complex_types.array_fragment, as dEQP logs it
precision highp float;
precision highp int;

attribute highp vec4 dEQP_Position;
attribute float a_in0;
varying float in0;

void main()
{
    gl_Position = dEQP_Position;
    in0 = a_in0;
}
