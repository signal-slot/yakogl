precision mediump float;
precision mediump int;

bool isOk (int a, int b)     { return (a == b); }
varying vec4 v_in0;
uniform int ref_out0;
int out0;


void main()
{
    ivec4 in0 = ivec4(v_in0 * 1.0025);

    out0 = int(in0);
    bool RES = isOk(out0, ref_out0);
gl_FragColor = vec4(RES, RES, RES, 1.0);

}
