attribute vec4 dEQP_Position;
int b = (1);
const bool c = int(-4) <= -4;
attribute float d;
const bool e = int(1) > 2;
int f = (int(-4));
const float g = 6.0 - float(5);
varying mediump vec4 a;

void main()
{
	gl_Position = dEQP_Position;
	f = int(float(g));
	b = int(e) * int(b);
	a = vec4(d, c, bool(b), 1);
}
