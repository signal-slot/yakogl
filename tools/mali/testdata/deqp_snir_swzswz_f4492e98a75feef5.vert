attribute vec4 dEQP_Position;
attribute float a;
const int b = ivec2(14, -8).g - -8;
attribute float c;
const bool d = bool(float(-7.0) + 8.0);
attribute float e;
vec3 f = (vec3(-3, 7.0, b)) + (vec3(b, -2, 6.0));
vec3 g = vec3(float(2.5), float(-4.75), float(-0.125)) * vec3(float(1), float(-0.5), 1);
const bool h = -3.25 - float(-5) <= float(2.5) - float(-1.5) + 0.001;
uniform mediump int i;
const ivec3 j = ivec3(float(10) * float(true), float(int(b)), int(7.75) * 1);
int k = ivec4(int(b), float(-7.0), true, int(b)).t;
bvec2 l = bvec2(float(-0.75) < float(2), float(-2) - -2.0);
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = vec4(0, 0.25, -0.0, 0).rbag * vec4(-3, -1.5, -2.0, false).bgra;
	if ((vec3(c, a, 2.5)) != g.gbr)
	{
		l = bvec4(d, 1, h, 0.0).arg.ps;
	}
	if (float(2) < float(bool(a)))
	{
		f = f;
		bool m = 6 * 1 < int(-9.0) - int(-9.75);
		g = vec3(-4.0, e, -1.375) * vec3(2, -0.25, -0.75) * (vec3(-0.5, -2.75, m));
		m = (int(-1.0)) < b;
		9.75;
	}
	l = l;
	k + j.z > 1 * 1 + i * int(h);
	if (bool(float(h)))
		if ((g) == f.tps)
			-7 + ivec3(e, d, true).x + int(float(a) * c);
		else 
			v_color = v_color * vec4(int(b), -2, float(a), float(true));
}
