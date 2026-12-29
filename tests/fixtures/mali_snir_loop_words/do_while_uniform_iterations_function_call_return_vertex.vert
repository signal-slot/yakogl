attribute highp vec4 a_position;
attribute highp vec4 a_coords;
varying mediump vec3 v_color;
uniform mediump int ui_zero, ui_one, ui_two, ui_three, ui_four, ui_five, ui_six;

mediump vec4 func (in mediump vec4 coords) { return coords.yzwx; }

void main()
{
    gl_Position = a_position;
    mediump vec4 coords = a_coords;
    mediump vec4 res = coords;
    	mediump int i = 0;
	do 
    {
        res = func(res);
    }  while (++i < ui_three);

    v_color = res.rgb;
}
