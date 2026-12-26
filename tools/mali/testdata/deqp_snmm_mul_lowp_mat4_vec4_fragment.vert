attribute highp vec4 a_position;
attribute lowp vec4 a_coords;
varying lowp vec4 v_coords;

void main (void)
{
    gl_Position = a_position;
    v_coords = a_coords;
}
