precision mediump float;
precision mediump int;

bool isOk (bvec4 a, bvec4 b) { return (a == b); }
varying float v_in0;
varying float in1;
varying float v_in2;
varying float v_in3;
uniform bvec4 ref_out0;
bvec4 out0;


void main()
{
    bool in0 = bool(v_in0);
int in2 = int(v_in2 * 1.0025);
bool in3 = bool(v_in3);

    out0 = bvec4(in0, in1, in2, in3);
    bool RES = isOk(out0, ref_out0);
gl_FragColor = vec4(RES, RES, RES, 1.0);

}
