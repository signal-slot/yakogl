attribute vec4 dEQP_Position;
const vec4 h = vec4(-4.25 + float(4.0), float(0), ivec4(true, 9, 1.0, true).z, false);
const bool g = ivec3(-1.5, -6, int(-2)) != ivec3(-1, -7, 1) + ivec3(6.0, 4.5, -2.0);
uniform mediump float f;
attribute float e;
const bool d = true;
const bool c = bvec4(false, float(0.5), float(g), int(g)).z;
attribute float b;
const bool j = g;
const bool k = ivec4(-6, 1.0, 8.0, 2.25) + ivec4(5, -5, -7.25, 0.0) == ivec4(4, 5.75, j, c).wzxy;
const int l = ivec3(2, true, 16).r * int(1);
const int m = 0 * (int(1));
attribute float n;
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = vec4(-22.5, 3, -5.5, -2) * vec4(-0.25, b, -1, e) + vec4(-1.0, -5, -5.0, -3.5).zxyw;
	vec4 a = (vec4(m, -2, 1, n) + vec4(m, l, k, f));
	int i = 0;
	if (j)
	{
		v_color = (vec4(i, int(1.0), i, int(b)));
		a = h.gbar * vec4(b, g, f, e).grba;
		v_color = ((vec4(d, 1, c, b)));
	}
	else 
		v_color = a;
}
