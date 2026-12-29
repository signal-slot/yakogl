precision mediump float;
attribute highp vec4 dEQP_Position;
attribute float in0;
varying float out0;


float func (float f);

void main()
{
    out0 = func(in0);
    gl_Position = dEQP_Position;

}

float func (mediump float f)
{
    return -f;
}
