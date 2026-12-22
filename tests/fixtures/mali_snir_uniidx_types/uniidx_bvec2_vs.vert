attribute highp vec4 a_position;
attribute highp vec4 a_coords;
varying mediump vec4 v_color;
uniform mediump int ui_zero, ui_one, ui_two, ui_three;
uniform bvec2 u_arr[4];

void main()
{
    gl_Position = a_position;
    bvec2 a = u_arr[ui_one];
    bvec2 b = u_arr[ui_two];
    v_color = vec4(vec2(a), vec2(b));
}
