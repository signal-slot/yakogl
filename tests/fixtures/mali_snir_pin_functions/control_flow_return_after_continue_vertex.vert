precision mediump float;
attribute highp vec4 dEQP_Position;
attribute float in0;
varying float out0;


float func (float a)
{
    for (int i = 0; i < 6; i++)
    {
        if (i == 4)
            continue;
        a = -a;
    }
    return a;
}

void main()
{
    
    out0 = func(in0);
    gl_Position = dEQP_Position;

}
