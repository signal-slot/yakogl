attribute highp vec4 a_position;
attribute highp vec4 a_coords;
varying highp vec4 v_color;

void main (void)
{
    gl_Position = a_position;
    v_color = vec4(a_coords.xyz, 1.0);
    return;
}
