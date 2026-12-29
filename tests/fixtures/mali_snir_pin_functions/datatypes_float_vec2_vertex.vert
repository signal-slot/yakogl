precision mediump float;
attribute highp vec4 dEQP_Position;
attribute vec2 in0;
varying float out0;


float func (vec2 a)
{
    return -(a.x + a.y);
}

void main()
{
    out0 = func(in0);
    gl_Position = dEQP_Position;

}
