precision mediump float;
bool isOk (float a, float b, float eps) { return (abs(a-b) <= (eps*abs(b) + eps)); }
uniform float ref_out0;
float out0;


float func (float f[3])
{
    return f[0];
}

float func (float f[4])
{
    return f[1];
}

void main ()
{
    
    float x[4];
    x[0] = -1.0;
    x[1] = 1.0;
    x[2] = x[3] = 0.0;
    out0 = func(x);
    bool RES = isOk(out0, ref_out0, 0.05);
gl_FragColor = vec4(RES, RES, RES, 1.0);

}
