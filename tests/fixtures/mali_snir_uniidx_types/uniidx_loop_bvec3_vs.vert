attribute highp vec4 a_position;
attribute highp vec4 a_coords;
varying mediump vec4 v_color;
uniform bvec3 u_arr[3];

void main()
{
    gl_Position = a_position;
    mediump vec4 res = a_coords;
    for (int i = 0; i < 3; i++)
        if (u_arr[i].y)
            res += vec4(0.25);
    v_color = res;
}
