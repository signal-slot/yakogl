attribute highp vec4 a_position;
varying mediump vec4 v_color;
attribute lowp vec2 a_coords;
attribute lowp mat2 a_mat2;

void main (void)
{
    gl_Position = a_position;
    lowp vec2 res = a_coords * a_mat2;
    v_color = vec4(res.x, res.y, res.x, 1.0);
}
