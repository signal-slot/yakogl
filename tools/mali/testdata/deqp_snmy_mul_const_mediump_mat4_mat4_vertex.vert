attribute highp vec4 a_position;
varying mediump vec4 v_color;
const mediump mat4 in0 = mat4(1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.2, -0.3, 0.2, 1.0);
const mediump mat4 in1 = mat4(1.2, 0.1, -0.2, 0.1, -0.2, 0.8, 0.1, 0.2, 0.4, -0.1, -1.1, 0.3, 0.1, -0.2, 0.3, 0.9);

void main (void)
{
    gl_Position = a_position;
    mediump mat4 res = in0 * in1;
    v_color = vec4(res[0].xyz+res[1].yzw+res[2].zwx+res[3].wxy, 1.0);
}
