precision mediump float;
precision mediump int;
bool isOk (int a, int b)     { return (a == b); }
varying float v_in0;
uniform int ref_out0;
int out0;


int step (float i, float j, int a) { return -a; }

void main()
{
    int in0 = int(v_in0 * 1.0025);

    out0 = step(0.0, 1.0, in0);
    bool RES = isOk(out0, ref_out0);
gl_FragColor = vec4(RES, RES, RES, 1.0);

}
