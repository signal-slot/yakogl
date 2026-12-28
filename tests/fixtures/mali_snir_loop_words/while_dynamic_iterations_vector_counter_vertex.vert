attribute highp vec4 a_position;
attribute highp vec4 a_coords;
attribute mediump float a_one;
varying mediump vec3 v_color;
uniform mediump int ui_zero, ui_one, ui_two, ui_three, ui_four, ui_five, ui_six;

void main()
{
    gl_Position = a_position;
    mediump int one = int(a_one + 0.5);
    mediump vec4 coords = a_coords;
    mediump vec4 res = coords;
    mediump ivec4 i = ivec4(0, 1, one*ui_three, 0);
    while (i.x < i.z) { res = res.yzwx; i.x += i.y; }
    v_color = res.rgb;
}
