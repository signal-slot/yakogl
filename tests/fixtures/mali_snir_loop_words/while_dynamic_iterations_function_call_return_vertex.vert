attribute highp vec4 a_position;
attribute highp vec4 a_coords;
attribute mediump float a_one;
varying mediump vec3 v_color;
uniform mediump int ui_zero, ui_one, ui_two, ui_three, ui_four, ui_five, ui_six;

mediump vec4 func (in mediump vec4 coords) { return coords.yzwx; }

void main()
{
    gl_Position = a_position;
    mediump int one = int(a_one + 0.5);
    mediump vec4 coords = a_coords;
    mediump vec4 res = coords;
    	mediump int i = 0;
    while(i++ < one*ui_three)
    {
        res = func(res);
    }
    v_color = res.rgb;
}
