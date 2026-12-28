attribute highp vec4 a_position;
varying mediump vec4 v_color;
const highp mat4 in0 = mat4(1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.2, -0.3, 0.2, 1.0);
attribute highp float a_coords;

void main (void)
{
    gl_Position = a_position;
    highp mat4 res = in0 * a_coords;
    v_color = vec4(res[0].xyz+res[1].yzw+res[2].zwx+res[3].wxy, 1.0);
}
