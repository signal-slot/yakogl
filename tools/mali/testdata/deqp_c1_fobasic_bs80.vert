attribute vec4 dEQP_Position;
const bool l = bool(bool(0));
uniform mediump int m;
const float n = float(0.5);
const bool o = bvec3(0, 1.0, l).r;
const float p = float(8.0) - float(7.5);
const vec4 q = vec4(-0.125, 0.25, n, -0.5) * vec4(1, true, -0.75, -1.0);
attribute float r;
const vec4 s = vec4(3.25, 11.75, -6, -3.0) * vec4(-1.75, 0.5, -1.25, 2.0);
const float t = (5.75);
const float u = float(-5.75);
varying mediump vec4 k;

void main()
{
	gl_Position = dEQP_Position;
	k = vec4(u, t, 7.5, -5.5) - s;
	k = k;
	if (int(r) < m)
		k = q * vec4(p, m, 1, 1.0);
	else 
		k = vec4(o, l, 0, n).sptq;
	vec2(m, l).x > -2.75;
}
