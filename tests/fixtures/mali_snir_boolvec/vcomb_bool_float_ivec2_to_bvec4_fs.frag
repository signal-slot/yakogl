precision mediump float;
precision mediump int;

bool isOk (bvec4 a, bvec4 b) { return (a == b); }
varying float v_in0;
varying float in1;
varying vec2 v_in2;
uniform bvec4 ref_out0;
bvec4 out0;


void main()
{
    bool in0 = bool(v_in0);
ivec2 in2 = ivec2(v_in2 * 1.0025);

    out0 = bvec4(in0, in1, in2);
    bool RES = isOk(out0, ref_out0);
gl_FragColor = vec4(RES, RES, RES, 1.0);

}
