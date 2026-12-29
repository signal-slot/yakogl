precision mediump float;
precision mediump int;

bool isOk (ivec2 a, ivec2 b) { return (a == b); }
varying float v_in0;
uniform ivec2 ref_out0;
ivec2 out0;


void main()
{
    int in0 = int(v_in0 * 1.0025);

    out0 = ivec2(in0);
    bool RES = isOk(out0, ref_out0);
gl_FragColor = vec4(RES, RES, RES, 1.0);

}
