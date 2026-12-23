attribute highp vec4 a_position;
attribute highp vec4 a_coords;
varying mediump vec4 v_color;
uniform mediump int ui_zero, ui_one, ui_two;
uniform mediump mat4 u_arr[3];

void main()
{
    gl_Position = a_position;
    highp vec4 r = u_arr[ui_one] * a_coords.xyzw;
    v_color = vec4(r.x, r.y, r.x + r.y, 1.0);
}
