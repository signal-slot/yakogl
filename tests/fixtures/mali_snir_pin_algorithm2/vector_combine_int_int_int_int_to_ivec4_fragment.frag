precision mediump float;
precision mediump int;

bool isOk (ivec4 a, ivec4 b) { return (a == b); }
varying float v_in0;
varying float v_in1;
varying float v_in2;
varying float v_in3;
uniform ivec4 ref_out0;
ivec4 out0;


void main()
{
    int in0 = int(v_in0 * 1.0025);
int in1 = int(v_in1 * 1.0025);
int in2 = int(v_in2 * 1.0025);
int in3 = int(v_in3 * 1.0025);

    out0 = ivec4(in0, in1, in2, in3);
    bool RES = isOk(out0, ref_out0);
gl_FragColor = vec4(RES, RES, RES, 1.0);

}
