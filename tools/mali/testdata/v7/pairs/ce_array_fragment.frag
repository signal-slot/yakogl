// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: The Khronos Group Inc.
// dEQP-GLES2.functional.shaders.constant_expressions.complex_types.array_fragment, as dEQP logs it
precision highp float;
bool isOk (float a, float b, float eps) { return (abs(a-b) <= (eps*abs(b) + eps)); }
varying float in0;
uniform float ref_out0;
float out0;


void main()
{
    float a[int(max(-1.0, 2.0))];
    a[0] = -1.0;
    a[1] = in0;
    out0 = a[int(min(1.0, 2.0))];
    bool RES = isOk(out0, ref_out0, 0.05);
gl_FragColor = vec4(RES, RES, RES, 1.0);

}
