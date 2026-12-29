precision mediump float;
precision mediump int;
bool isOk (int a, int b)     { return (a == b); }
varying float v_in0;
uniform int ref_out0;
int out0;


int func (in lowp int a)
{
    a = -a;
    return 2 * a;
}

void main()
{
    int in0 = int(v_in0 * 1.0025);

    int f = in0;
    int g = func(f);
    out0 = f + g;
    bool RES = isOk(out0, ref_out0);
gl_FragColor = vec4(RES, RES, RES, 1.0);

}
