attribute highp vec4 a_position;
attribute mediump mat3 a_mat3;
varying mediump mat3 v_mat3;
attribute mediump vec3 a_coords;
varying mediump vec3 v_coords;

void main (void)
{
    gl_Position = a_position;
    v_mat3 = a_mat3;
    v_coords = a_coords;
}
