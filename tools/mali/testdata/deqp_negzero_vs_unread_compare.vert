attribute vec4 dEQP_Position;
attribute float e;
varying mediump vec4 v_color;
float h = -2.25;

void main()
{
	gl_Position = dEQP_Position;
	v_color = vec4(e, 0.0, 0.0, 1.0);
	{
		v_color = vec4(e * 2.0);
		(v_color.x * -0.0) < h;
	}
}
