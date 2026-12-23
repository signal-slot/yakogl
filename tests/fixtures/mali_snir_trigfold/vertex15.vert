attribute vec4 dEQP_Position;
attribute float a;
attribute vec4 d;
const float e = float(3.5) * 1.0 * (float(-0.25));
const bool i = (bvec2(1, false)).x;
const bool j = (bvec2(i, 1.0).t);
const bool k = bool(-0.5 * -2.0);
const float l = cos(vec2(e, false)).y;
const bool m = bool(vec4(l, true, 1.0, i).z);
const float n = 1.5;
const bool o = bvec4(i, 0, 1, false).pstq.t;
const bool p = (o);
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = vec4(float(-8.3) - float(-8.45), ivec3(5.25, o, e).z, int(n) + int(-5), float(9) * -1.0);
	ivec2 h = ivec2(-7.5, l) - ivec2(true, -2) - ivec2(e, true) * ivec2(p, true);
	float c = vec3(o, 0.375, e).t * (float(n));
	h = ivec2(m, 7.75) * ivec2(l, k) * ivec4(j, j, 1.0, i).pq;
	float g = float(2) - 0.0 - tan(c);
	float f = atan(atan(float(g)));
	float b = asin(sin(f));
	c = tan(sin(e));
	v_color = sin(d * vec4(c, b, false, a));
}
