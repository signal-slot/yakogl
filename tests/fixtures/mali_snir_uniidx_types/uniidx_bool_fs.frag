varying mediump vec4 v_coords;
uniform mediump int ui_zero, ui_one, ui_two, ui_three;
uniform bool u_arr[4];

void main()
{
    bvec4 res = bvec4(u_arr[ui_zero], u_arr[ui_one], u_arr[ui_two], u_arr[ui_three]);
    gl_FragColor = vec4(res);
}
