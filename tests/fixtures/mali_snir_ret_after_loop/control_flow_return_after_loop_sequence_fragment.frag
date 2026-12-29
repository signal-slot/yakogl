precision mediump float;
bool isOk (float a, float b, float eps) { return (abs(a-b) <= (eps*abs(b) + eps)); }
varying float in0;
uniform float ref_out0;
float out0;


float func (float a)
{
    int i;
    for (i = 0; i < 6; i++) // negate a
    {
        a = -a;
        if (i == 4)
            a = -a;
    }

    for (; i < 10; i++) // keep a
    {
        if (i == 8)
            continue;
        else if (i == 9)
            break;
        a = -a;
    }

    return a;
}

void main()
{
    
    out0 = func(in0);
    bool RES = isOk(out0, ref_out0, 0.05);
gl_FragColor = vec4(RES, RES, RES, 1.0);

}
