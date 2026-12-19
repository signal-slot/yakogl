attribute vec4 dEQP_Position;
attribute float a;
attribute float b;
int c = -17 + int(-1.0) - int(-10.5) * int(1);
uniform mediump int d;
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = vec4(int(d), bool(a), c, float(8)).qtsp;
	v_color = sin(asin(vec4(a, b, 0, a)));
}
