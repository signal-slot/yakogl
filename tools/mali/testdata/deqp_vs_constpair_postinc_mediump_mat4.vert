attribute highp vec4 a_position;
varying mediump vec4 v_color;
attribute mediump mat4 a_mat4;

void main (void)
{
    gl_Position = a_position;
    mediump mat4 tmpValue = a_mat4;
    mediump mat4 res = tmpValue++;
    v_color = vec4(res[0].xyz+res[1].yzw+res[2].zwx+res[3].wxy, 1.0) + vec4(tmpValue[0].xyz+tmpValue[1].yzw+tmpValue[2].zwx+tmpValue[3].wxy, 0.0);
}
