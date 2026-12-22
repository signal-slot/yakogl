varying mediump vec4 v_coords;
uniform mediump int ui_zero, ui_one, ui_two, ui_three;
uniform bvec2 u_arr[4];

void main()
{
    bvec2 a = u_arr[ui_one];
    bvec2 b = u_arr[ui_two];
    gl_FragColor = vec4(vec2(a), vec2(b));
}
