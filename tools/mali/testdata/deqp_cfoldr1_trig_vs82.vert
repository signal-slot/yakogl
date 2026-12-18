attribute vec4 dEQP_Position;
const vec4 e = vec4(-5.125 - float(-7.0), 9.5 + float(-6.75), float(float(-0.625)), sin(float(-0.375)));
const float d = float(float(-4.25) - float(-3.5));
const float c = (float(0.25) * float(true));
const int b = (int(5.0) + -3);
uniform mediump int a;
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = e * vec4(d, c, b, float(a));
	v_color = atan(vec4(0, a, -0.5, 2) * v_color);
}
