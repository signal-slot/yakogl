attribute vec4 dEQP_Position;
const bool t = int(2.0) > int(6);
uniform mediump int s;
attribute float r;
attribute float q;
const bool p = int(-2.0) < int(2.75);
const bool o = ivec3(t, 3.0, 1.5) != ivec3(0.0, 3, 0.5);
vec4 h = vec4(-3.25, -3.5, 1, -2.75) - vec4(-6.0, -5, 3, -2.5);
vec4 i = vec4(int(1.75), float(-4.0), int(5), float(-28.5));
const float j = 1.0;
int k = int(5.5) + -5;
ivec3 l = ivec3(j, -5, p) + ivec3(j, 8, -8);
attribute float m;
attribute float n;
varying mediump vec4 g;
varying mediump vec4 a;

void main()
{
	gl_Position = dEQP_Position;
	g = (vec4(t, s, r, 7.5));
	a = vec4(q, p, int(o), int(0));
	if (float(n) <= m + 0.001)
		l.t < int(k) * int(j);
	else 
		g = i * h;
	a = a.tsqp;
}
