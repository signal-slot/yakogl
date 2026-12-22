attribute highp vec4 a_position;
attribute highp vec4 a_coords;
varying mediump vec4 v_color;
uniform mediump ivec3 u_arr[4];

void main()
{
    gl_Position = a_position;
    mediump ivec3 res = ivec3(0);
    for (int i = 0; i < 4; i++)
        res += u_arr[i];
    v_color = a_coords + vec4(vec3(res), 0.0);
}
