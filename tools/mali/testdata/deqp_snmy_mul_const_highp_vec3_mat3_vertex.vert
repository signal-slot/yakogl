attribute highp vec4 a_position;
varying mediump vec4 v_color;
attribute highp vec3 a_coords;
const highp mat3 in1 = mat3(1.2, 0.1, 0.2, 0.1, 0.9, -0.1, -0.1, 0.2, 0.7);

void main (void)
{
    gl_Position = a_position;
    highp vec3 res = a_coords * in1;
    v_color = vec4(res, 1.0);
}
