attribute vec4 dEQP_Position;
attribute float j;
int i = int(1.0) + 1;
const bool d = float(0) + 0.001 >= float(2.5);
const float e = float(-1.25) - -1.0;
const int f = int(int(-1.0));
const float g = float(-9.75) - -8.0;
attribute vec4 h;
varying mediump vec4 a;

void main()
{
	gl_Position = dEQP_Position;
	a = (vec4(0, e, j, i));
	vec4 c = (h);
	c = h * vec4(g, f, e, d);
}
