attribute highp vec4 a_position;
attribute highp vec4 a_coords;
varying mediump vec3 v_color;
uniform lowp float uf_one;

void main()
{
    gl_Position = a_position;
    mediump vec4 coords = a_coords;
    mediump vec4 res = coords;
	lowp float ndx = 0.05;
    do
    {
        res = res.yzwx;
		ndx += 0.333333;
    } while (ndx < 1.0);
    v_color = res.rgb;
}
