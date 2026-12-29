attribute highp vec4 a_position;
attribute lowp mat3 a_mat3;
varying lowp mat3 v_mat3;
attribute lowp vec3 a_coords;
varying lowp vec3 v_coords;

void main (void)
{
    gl_Position = a_position;
    v_mat3 = a_mat3;
    v_coords = a_coords;
}
