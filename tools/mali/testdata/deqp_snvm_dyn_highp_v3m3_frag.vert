attribute highp vec4 a_position;
attribute highp vec3 a_coords;
varying highp vec3 v_coords;
attribute highp mat3 a_mat3;
varying highp mat3 v_mat3;

void main (void)
{
    gl_Position = a_position;
    v_coords = a_coords;
    v_mat3 = a_mat3;
}
