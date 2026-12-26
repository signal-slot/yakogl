attribute highp vec4 a_position;
attribute highp vec4 a_coords;
varying mediump vec3 v_color;

void main()
{
    gl_Position = a_position;
    mediump vec4 coords = a_coords;
    mediump vec4 res = coords;
	lowp int ndx = 0;
    while (ndx < 3)
    {
        res = res.yzwx;
		ndx++;
    }
    v_color = res.rgb;
}
