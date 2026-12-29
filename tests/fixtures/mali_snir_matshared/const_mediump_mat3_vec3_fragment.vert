attribute highp vec4 a_position;
attribute mediump vec3 a_coords;
varying mediump vec3 v_coords;

void main (void)
{
    gl_Position = a_position;
    v_coords = a_coords;
}
