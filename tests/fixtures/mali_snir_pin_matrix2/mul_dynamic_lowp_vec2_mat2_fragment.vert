attribute highp vec4 a_position;
attribute lowp vec2 a_coords;
varying lowp vec2 v_coords;
attribute lowp mat2 a_mat2;
varying lowp mat2 v_mat2;

void main (void)
{
    gl_Position = a_position;
    v_coords = a_coords;
    v_mat2 = a_mat2;
}
