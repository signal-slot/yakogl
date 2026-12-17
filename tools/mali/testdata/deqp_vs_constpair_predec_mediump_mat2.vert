attribute highp vec4 a_position;
varying mediump vec4 v_color;
attribute mediump mat2 a_mat2;

void main (void)
{
    gl_Position = a_position;
    mediump mat2 tmpValue = a_mat2;
    mediump mat2 res = --tmpValue;
    v_color = vec4(res[0][0], res[1][0], res[0][1]+res[1][1], 1.0) + vec4(tmpValue[0][0], tmpValue[1][0], tmpValue[0][1]+tmpValue[1][1], 0.0);
}
