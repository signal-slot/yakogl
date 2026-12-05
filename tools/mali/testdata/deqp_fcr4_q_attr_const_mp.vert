attribute highp vec4 a_position;
varying mediump vec4 v_color;
attribute mediump vec2 a_coords;

void main (void)
{
    gl_Position = a_position;
    v_color = vec4(a_coords.x, a_coords.y, a_coords.x, 1.0);
}
