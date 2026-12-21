attribute vec4 dEQP_Position;
attribute vec4 h;
attribute float b;
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	vec4 m = h * 2.0;
	float d = b;
	if (1.5 < cos(m).y)
		d = 3.0;
	v_color = vec4(d);
}
