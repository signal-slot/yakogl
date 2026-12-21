precision mediump float;
attribute highp vec4 dEQP_Position;
attribute mat4 in0;
varying float out0;


float func (mat4 a)
{
    return -(a[0][0] + a[0][1] + a[0][2] + a[0][3] + a[1][0] + a[1][1] + a[1][2] + a[1][3] + a[2][0] + a[2][1] + a[2][2] + a[2][3] + a[3][0] + a[3][1] + a[3][2] + a[3][3]);
}

void main()
{
    out0 = func(in0);
    gl_Position = dEQP_Position;

}
