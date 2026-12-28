precision mediump float;
attribute highp vec4 dEQP_Position;
attribute float in0;
varying float out0;


float func ();

void main()
{
    out0 = func() * in0;
    gl_Position = dEQP_Position;

}

float func (void)
{
    return -1.0;
}
