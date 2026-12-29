attribute highp vec4 a_position;
attribute lowp mat2 a_mat2;
varying lowp mat2 v_mat2;
attribute lowp vec2 a_coords;
varying lowp vec2 v_coords;

void main (void)
{
    gl_Position = a_position;
    v_mat2 = a_mat2;
    v_coords = a_coords;
}
