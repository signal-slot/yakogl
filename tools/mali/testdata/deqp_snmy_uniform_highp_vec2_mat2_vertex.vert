attribute highp vec4 a_position;
varying mediump vec4 v_color;
attribute highp vec2 a_coords;
uniform highp mat2 u_in1;

void main (void)
{
    gl_Position = a_position;
    highp vec2 res = a_coords * u_in1;
    v_color = vec4(res.x, res.y, res.x, 1.0);
}
