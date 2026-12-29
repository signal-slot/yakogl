attribute vec4 dEQP_Position;
const vec4 u = vec4(float(-8), -1.5, -8.0, -2.5);
const vec4 t = vec4(-2, -3.25, -8, -8.0).qspt;
float s = float(-2.5) + float(1);
attribute float r;
attribute float m;
const bool n = int(-3) < int(0);
const bool o = n;
const float p = float(-6);
const int q = ivec2(o, 3).y;
varying mediump vec4 l;
varying mediump float a;
varying mediump float c;
varying mediump float e;

void main()
{
	gl_Position = dEQP_Position;
	l = u - t;
	a = s - s;
	c = r - 7.5;
	e = vec4(-2.45, q, r, q).s;
	if (3 <= q)
		c = 9.0 + p;
	if (bool(int(o)))
		a = a * float(n);
	a = m * 0.5;
}
