attribute highp vec4 a_position;
attribute highp vec4 a_coords;
varying mediump vec4 v_color;
uniform mediump int ui_zero, ui_one, ui_two, ui_three;
uniform bool u_arr[4];

void main()
{
    gl_Position = a_position;
    bvec4 res = bvec4(u_arr[ui_zero], u_arr[ui_one], u_arr[ui_two], u_arr[ui_three]);
    v_color = vec4(res);
}
