attribute vec4 dEQP_Position;
const bool b = ivec4(bool(0.0), -1.0, float(-1.0), -1.0) == ivec4(float(0), float(-1.0), float(-1), int(-1.0));
const int c = (int(-3) - int(-3));
const bool d = bvec3(b, 0.0, b).br.t;
const bool e = vec4(0.5, -0.5, 0.5, 0.0).zxwy != vec4(1, 0.5, c, 0.5) * vec4(0.5, 1.0, 1.75, -1);
attribute float f;
uniform mediump int g;
uniform mediump float h;
ivec3 i = (ivec3(3.25, 4, 1.75)) * ivec3(1, d, d);
const bvec4 j = bvec4(c + int(d), bvec2(d, true).r, bool(c), c);
attribute float k;
attribute vec2 l;
attribute float m;
const bvec2 n = (bvec2(0.5, b)).st;
varying mediump vec4 a;

void main()
{
	gl_Position = dEQP_Position;
	a = (vec4(-7.75, 5, -4.75, -7)) + vec4(7.5, float(-3.5), 5, 6.0);
	if (i * ivec3(d, true, b) == ivec3(7, m, 4.0) - i)
		if (false)
			a = vec4(c, 12.875, 60, -10).bagr * a;
		else 
			i = ivec3(c, int(d) * g, float(f));
	else 
		a = vec4(n.y, ivec4(e, m, 7.75, -15).x, l.g, int(int(k)));
	a = vec4(j.t, i.b, g + int(h), (bool(g)));
	a = vec4(0, f, bool(e), 0) * vec4(d, -1, c, b).grba;
}
