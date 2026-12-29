attribute vec4 dEQP_Position;
const int g = int(7.0) * int(2.0);
uniform mediump float f;
attribute float b;
float c = vec2(false, g).s;
const bool d = bool(0);
float e = float(d) - float(-3.0);
varying mediump float a;

void main()
{
	gl_Position = dEQP_Position;
	a = vec4(g, false, e, f).q;
	e = float(5) + -4.0;
	if ((d))
		c = float(c);
	else 
		a = b - 1.0;
}
