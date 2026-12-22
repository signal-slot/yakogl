precision mediump float;
bool isOk (float a, float b, float eps) { return (abs(a-b) <= (eps*abs(b) + eps)); }
varying float in0;
uniform float ref_out0;
float out0;


float func (float a)
{
    for (int i = 0; i < 6; i++)
    {
        if (i == 0)
            continue;
        else if (i == 1)
        {
        }
        else if (i == 3)
            break;
        else
            return a;
        a = -a;
    }

    return 1.0;
}

void main()
{
    
    out0 = func(in0);
    bool RES = isOk(out0, ref_out0, 0.05);
gl_FragColor = vec4(RES, RES, RES, 1.0);

}
