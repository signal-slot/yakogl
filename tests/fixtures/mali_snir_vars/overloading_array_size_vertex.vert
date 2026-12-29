precision mediump float;
attribute highp vec4 dEQP_Position;
varying float out0;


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
    gl_Position = dEQP_Position;

}
