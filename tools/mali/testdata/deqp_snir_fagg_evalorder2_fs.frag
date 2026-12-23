precision mediump float;
bool isOk (int a, int b)     { return (a == b); }
varying float v_in0;
uniform int ref_out0;
int out0;


int g;

int modG (int v)
{
    g += v;
    return v;
}

int func (float a, int b, bool c, int d)
{
    if (c)
        return b + int(a) + d;
    else
        return -1;
}

void main ()
{
    int in0 = int(v_in0 * 1.0025);

    out0 = func(float(g = in0), modG(2), --g > 0, g);
    bool RES = isOk(out0, ref_out0);
gl_FragColor = vec4(RES, RES, RES, 1.0);

}
