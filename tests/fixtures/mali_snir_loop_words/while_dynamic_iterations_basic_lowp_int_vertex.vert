attribute highp vec4 a_position;
attribute highp vec4 a_coords;
attribute mediump float a_one;
varying mediump vec3 v_color;
uniform lowp int ui_three;

void main()
{
    gl_Position = a_position;
    mediump vec4 coords = a_coords;
    lowp int one = int(a_one + 0.5);
    mediump vec4 res = coords;
	lowp int ndx = 0;
    while (ndx < ui_three*one)
    {
        res = res.yzwx;
		ndx++;
    }
    v_color = res.rgb;
}
