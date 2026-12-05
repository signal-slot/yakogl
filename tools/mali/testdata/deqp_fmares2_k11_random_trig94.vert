attribute vec4 dEQP_Position;
const int c = 3 + int(3) - 6;
const float b = cos(float(0.0)) - tan(float(c));
uniform mediump float a;
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = atan(vec4(bool(c), a, b, a));
}
