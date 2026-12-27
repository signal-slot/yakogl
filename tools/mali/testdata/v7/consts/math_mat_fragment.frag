// dEQP-GLES2.functional.shaders.constant_expressions.operators.math_mat_fragment
precision highp float;
bool isOk (float a, float b, float eps) { return (abs(a-b) <= (eps*abs(b) + eps)); }
uniform float ref_out0;
float out0;


void main()
{
    const mat3 a = mat3(3.0) * mat3(4.0);
    const mat4 b = mat4(a[1][1])*2.0;
    const mat2 c = mat2(b[0][0]) / 3.0;
    out0 = c[0][0]+c[1][0];
    bool RES = isOk(out0, ref_out0, 0.05);
gl_FragColor = vec4(RES, RES, RES, 1.0);

}
