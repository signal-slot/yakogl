attribute vec4 dEQP_Position;
vec4 m = vec4(2 * int(1.0), (4.25), float(-7.75) + float(2.0), (float(2)));
const vec4 n = vec4(-3.75, 5.0, -6.75, 7.0).qtsp + vec4(-3.5, 6.0, 1.125, 10.0) * vec4(1, -0.25, -1.25, 0.75);
const bool o = (float(-3)) + 0.001 >= float(1.25) + -4.25;
int p = int(float(8.25) + float(0));
float q = (8.0) - (float(3.5));
const bool r = bool(ivec2(0, -3) != ivec2(o, true));
attribute vec4 s;
uniform mediump int t;
int u = int(5) + -4 + (-1);
varying mediump vec4 d;
varying mediump float g;
varying mediump float h;

void main()
{
	gl_Position = dEQP_Position;
	d = ((vec4(-1, 1, u, o)));
	g = (float(-17)) + (float(p));
	h = float(-2.625) * -1.5 + float(true) * float(-1.75);
	if (vec4(-5.0, 7.25, 0.75, -5) - vec4(t, q, u, t) == s)
		if ((vec3(q, r, q)) == vec3(p, int(h), float(o)))
			true;
		else 
			m = (m) - n;
	if ((bool(1)))
	{
	}
}
