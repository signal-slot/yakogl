attribute highp vec4 a_position;
attribute highp mat4 a_mat4;
varying highp mat4 v_mat4;
attribute highp vec4 a_coords;
varying highp vec4 v_coords;

void main (void)
{
    gl_Position = a_position;
    v_mat4 = a_mat4;
    v_coords = a_coords;
}
