attribute highp vec4 a_position;
varying mediump vec4 v_color;
attribute mediump mat3 a_mat3;
attribute mediump float a_coords;

void main (void)
{
    gl_Position = a_position;
    mediump mat3 res = a_mat3 - a_coords;
    v_color = vec4(res[0]+res[1]+res[2], 1.0);
}
