precision mediump float;
precision mediump int;

bool isOk (bvec2 a, bvec2 b) { return (a == b); }
varying float in0;
varying float in1;
uniform bvec2 ref_out0;
bvec2 out0;


void main()
{
    
    out0 = bvec2(in0, in1);
    bool RES = isOk(out0, ref_out0);
gl_FragColor = vec4(RES, RES, RES, 1.0);

}
