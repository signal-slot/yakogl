varying mediump vec4 v_coords;
uniform mediump int ui_zero, ui_one, ui_two, ui_three;
uniform mediump ivec4 u_arr[4];

void main()
{
    mediump ivec4 res = ivec4(0);
    res += u_arr[ui_zero];
    res += u_arr[ui_one];
    res += u_arr[ui_two];
    res += u_arr[ui_three];
    gl_FragColor = vec4(res);
}
