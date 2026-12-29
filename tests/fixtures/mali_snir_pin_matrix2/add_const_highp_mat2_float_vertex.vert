attribute highp vec4 a_position;
varying mediump vec4 v_color;
const highp mat2 in0 = mat2(0.6, 0.7, -1.0, 0.4);
attribute highp float a_coords;

void main (void)
{
    gl_Position = a_position;
    highp mat2 res = in0 + a_coords;
    v_color = vec4(res[0][0], res[1][0], res[0][1]+res[1][1], 1.0);
}
