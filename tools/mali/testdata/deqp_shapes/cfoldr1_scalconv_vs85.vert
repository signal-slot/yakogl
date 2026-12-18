attribute vec4 dEQP_Position;
attribute vec4 b;
attribute vec4 c;
attribute float d;
const int e = -2;
const bool f = true;
attribute vec4 g;
const int h = (26 + -8);
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = vec4(float(4.0) - float(4.5), -3.0 * -0.25, (2), -2.5 * float(1.0));
	v_color = (v_color * vec4(e, -1.0, 0.5, 0.5));
	v_color = vec4(2.75, d, h, 4) * b * v_color;
	v_color = (g) - v_color * c;
	vec4 a = vec4(-5.5, f, e, d) * c * (c);
	a = b;
}
