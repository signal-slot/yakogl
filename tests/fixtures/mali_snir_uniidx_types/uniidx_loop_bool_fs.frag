varying mediump vec4 v_coords;
uniform bool u_arr[4];

void main()
{
    mediump float res = 0.0;
    for (int i = 0; i < 4; i++)
        if (u_arr[i])
            res += 0.25;
    gl_FragColor = vec4(res, 0.0, 0.0, 1.0);
}
