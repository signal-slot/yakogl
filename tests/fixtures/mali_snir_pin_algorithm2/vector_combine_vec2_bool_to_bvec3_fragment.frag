precision mediump float;
precision mediump int;

bool isOk (bvec3 a, bvec3 b) { return (a == b); }
varying vec2 in0;
varying float v_in1;
uniform bvec3 ref_out0;
bvec3 out0;


void main()
{
    bool in1 = bool(v_in1);

    out0 = bvec3(in0, in1);
    bool RES = isOk(out0, ref_out0);
gl_FragColor = vec4(RES, RES, RES, 1.0);

}
