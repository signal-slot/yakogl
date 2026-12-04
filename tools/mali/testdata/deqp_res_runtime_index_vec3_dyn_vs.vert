attribute highp vec4 a_position;
attribute highp vec4 a_coords;
varying mediump vec4 v_color;
uniform mediump int ui_four;
uniform mediump vec3 u_arr[4];

void main()
{
    gl_Position = a_position;
    mediump vec3 res = vec3(0.0);
    for (int i = 0; i < ui_four; i++)
        res += u_arr[i];
    v_color = vec4(res, 1.0);
}
