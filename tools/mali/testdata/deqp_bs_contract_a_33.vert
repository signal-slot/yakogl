attribute vec4 dEQP_Position;
const float w = -5.5;
const float v = float(float(-13));
const float u = vec3(11, false, -0.5).b;
const vec4 t = vec4(0.5, 6.75, 4, 7.0).qstp;
uniform mediump int g;
attribute float h;
vec4 i = vec4(0.375, 14.0, -4, -6.0) * vec4(u, -0.5, -1, 0.75);
const vec4 j = vec4(10.0, -11.5, 3.25, -6.5) + vec4(-4, -0.5, w, 5.5);
const bvec2 k = bvec2(float(false), bool(false));
const float l = vec3(true, -1.75, true).t;
const bool m = int(1) > -2;
const float n = -3.25 - float(-2.0);
const int o = int(-2.0);
const float p = (-3.625);
const float q = (-4.875);
vec2 r = (vec2(-3, u));
attribute vec2 s;
varying mediump vec4 d;

void main()
{
	gl_Position = dEQP_Position;
	d = vec4(-0.5, w, v, u) + t;
	if (s == r)
		d = vec4(q, -5, p, o) * vec4(n, m, 1.75, l);
	if (k.r)
		d = j - i;
	int(int(h)) < (g);
}
