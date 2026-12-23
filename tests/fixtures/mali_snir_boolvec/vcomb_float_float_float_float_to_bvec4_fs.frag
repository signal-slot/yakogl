precision mediump float;
precision mediump int;

bool isOk (bvec4 a, bvec4 b) { return (a == b); }
varying float in0;
varying float in1;
varying float in2;
varying float in3;
uniform bvec4 ref_out0;
bvec4 out0;


void main()
{
    
    out0 = bvec4(in0, in1, in2, in3);
    bool RES = isOk(out0, ref_out0);
gl_FragColor = vec4(RES, RES, RES, 1.0);

}
