attribute highp vec4 a_position;
varying mediump vec4 v_color;
uniform mediump mat2 u_in0;
attribute mediump vec2 a_coords;

void main (void)
{
    gl_Position = a_position;
    mediump vec2 res = u_in0 * a_coords;
    v_color = vec4(res.x, res.y, res.x, 1.0);
}
