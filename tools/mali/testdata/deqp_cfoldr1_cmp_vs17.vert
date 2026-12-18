attribute vec4 dEQP_Position;
attribute vec4 e;
int a = int(float(4.0)) - 3;
const bool b = float(8.0) - float(5.0) <= float(2.0) - float(-0.5) + 0.001;
attribute float c;
vec4 d = (vec4(-7.0, 6, -6.75, -2.25)) - (vec4(-8, 6.5, -6.5, -2));
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = e * d * vec4(0, 2, -0.5, 0.25);
	d = v_color;
	v_color = (vec4(bool(c), c, int(b), a));
}
