attribute highp vec4 a_position;
varying mediump vec4 v_color;
attribute mediump mat3 a_mat3;

void main (void)
{
    gl_Position = a_position;
    mediump mat3 tmpValue = a_mat3;
    mediump mat3 res = ++tmpValue;
    v_color = vec4(res[0]+res[1]+res[2], 1.0) + vec4(tmpValue[0]+tmpValue[1]+tmpValue[2], 0.0);
}
