precision mediump float;
precision mediump int;

bool isOk (int a, int b)     { return (a == b); }
varying vec2 v_in0;
uniform int ref_out0;
int out0;


void main()
{
    ivec2 in0 = ivec2(v_in0 * 1.0025);

    out0 = int(in0);
    bool RES = isOk(out0, ref_out0);
gl_FragColor = vec4(RES, RES, RES, 1.0);

}
