attribute highp vec4 a_position;
varying mediump vec4 v_color;
attribute highp vec3 a_coords;
uniform highp mat3 u_in1;

void main (void)
{
    gl_Position = a_position;
    highp vec3 res = a_coords * u_in1;
    v_color = vec4(res, 1.0);
}
