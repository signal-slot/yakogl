attribute highp vec4 a_position;
attribute lowp vec4 a_coords;
varying lowp vec4 v_coords;
attribute lowp mat4 a_mat4;
varying lowp mat4 v_mat4;

void main (void)
{
    gl_Position = a_position;
    v_coords = a_coords;
    v_mat4 = a_mat4;
}
