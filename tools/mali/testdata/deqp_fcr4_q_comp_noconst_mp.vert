attribute highp vec4 a_position;
varying mediump vec4 v_color;
attribute mediump vec2 a_coords;

void main (void)
{
    gl_Position = a_position;
    mediump vec2 res = a_coords * 2.0;
    v_color = vec4(res.x, res.y, res.x, res.y);
}
