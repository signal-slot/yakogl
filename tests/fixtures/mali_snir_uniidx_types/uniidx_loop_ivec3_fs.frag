varying mediump vec4 v_coords;
uniform mediump ivec3 u_arr[4];

void main()
{
    mediump ivec3 res = ivec3(0);
    for (int i = 0; i < 4; i++)
        res += u_arr[i];
    gl_FragColor = vec4(vec3(res), 1.0);
}
