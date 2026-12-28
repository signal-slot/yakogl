precision mediump float;
attribute highp vec4 dEQP_Position;
attribute mat2 in0;
varying float out0;


float func (mat2 a)
{
    return -(a[0][0] + a[0][1] + a[1][0] + a[1][1]);
}

void main()
{
    out0 = func(in0);
    gl_Position = dEQP_Position;

}
