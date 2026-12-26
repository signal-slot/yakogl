attribute highp vec4 a_position;
varying mediump vec4 v_color;
attribute highp vec3 a_coords;
attribute highp mat3 a_mat3;

void main (void)
{
    gl_Position = a_position;
    highp vec3 res = a_coords * a_mat3;
    v_color = vec4(res, 1.0);
}
