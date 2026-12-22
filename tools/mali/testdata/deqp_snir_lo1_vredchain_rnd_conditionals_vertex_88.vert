attribute vec4 dEQP_Position;
const bool a = ((bool(true)));
const bool b = float(6) + float(-5) + 0.001 >= float(-1) * 0.0;
const bool c = (float(7) + 0.001 >= float(6.75));
attribute float d;
const int e = int(-9.0 - float(-4.0));
const float f = (vec3(e, 1.0, 1.0).g);
const int g = int(8.0) - 3 - ivec4(a, 3.0, f, a).y;
int h = 9 * (int(f));
ivec2 o = ivec2(f > float(-2), (f));
attribute float n;
const bool m = bvec2(1.0, float(0)).r;
const int l = ivec3(int(f), int(-5), f).z;
attribute vec2 k;
uniform mediump vec2 j;
const int i = (l) * 1;
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = (vec4(i, 0, 1, 1).wyxz);
	o = ivec2(vec3(a, b, d).s, true);
	if (ivec4(-4.0, -2, -4.0, h) - ivec4(-7, -7.25, 0, 4.25) == ivec4(4.5, 2.25, -4.0, 1.75).ywzx)
	{
		o = (o);
		v_color = vec4(-11, true, -2.5, 2.25) + vec4(3.5, 0, -1.5, -4.5) - (vec4(-7.5, 0.5, -4.25, -3));
		v_color = (vec4(-0.5, -1, 0, n)) * vec4(l, n, -1, n).zwxy;
	}
	if (c)
	{
		int q = int(-7.0) + int(-4.0) + h;
		int p = q * (int(true));
		v_color = vec4(int(p) <= p, o == ivec2(n, m), 0 * l, k == j);
		((int(true)) * (i));
		h = h;
	}
	float(h - g) > float(2.75) * float(bool(f));
	if (bool(5.5 + float(e)))
		if (c)
			v_color = vec4(d, c, b, a).gbra;
}
