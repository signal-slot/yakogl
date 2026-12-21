attribute vec4 dEQP_Position;
attribute float b;
attribute vec4 h;
float d = 0.5;
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	d = b * 3.0;
	float s = (7.625 + d) + -3.5 * 2.0;
	v_color = vec4(s, h.y, h.z, 1.0);
}
