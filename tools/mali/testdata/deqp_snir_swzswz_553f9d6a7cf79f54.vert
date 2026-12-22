attribute vec4 dEQP_Position;
uniform mediump float a;
const float b = -9.75 - float(-5.5) + 4.0;
const float c = 0.25;
const float d = -1.25;
const float e = (float(-2.5)) - -2.0;
const float f = vec4(false, -2.25, -1, -13).t - e * float(true);
attribute float g;
uniform mediump float h;
const int i = ivec3(true, bool(1), int(-8.0)).b;
const vec4 j = ((vec4(4, -2.5, 9.625, 7.625)));
uniform mediump float k;
int m = (int(-6.0) * int(1));
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = vec4(d, -2, 0, 1.5).barg.abgr;
	bvec4 l = ((bvec4(c, 1, 1, 0)));
	float n = (float(3.5));
	n = 12.0 - (n);
	v_color = (vec4(m, n, -6.5, m)) * v_color;
	l = l;
	v_color = vec4(int(true) + int(k), true, (e), bool(int(c)));
	v_color = j;
	v_color = v_color * vec4(0.5, -1.5, -1, -1.0) + vec4(i, h, -2.5, g) * vec4(-0.25, 1.5, d, f);
	v_color = v_color * vec4(e, b, d, -0.75) * (vec4(c, 0.5, b, a));
	v_color = v_color * vec4(-0.25, -0.5, b, a).agbr;
}
