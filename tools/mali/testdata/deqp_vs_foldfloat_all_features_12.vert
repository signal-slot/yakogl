attribute vec4 dEQP_Position;
int l = (ivec4(true, -2, -3.75, true).qpts.wzxy.y);
uniform mediump vec4 a;
vec4 b = (vec4(40, -4.875, -4.0, -12.0) * vec4(0.75, -1.0, 1.25, 1.0) + vec4(float(-2.75), int(-3.0), 5.75, 7)) * vec4(0.25, vec4(6.0, -1.0, true, true).agr.t, atan(vec4(false, -6, -1.25, true).z), float(-1.5) * log2(float(2.0)));
attribute float c;
const bvec4 d = (bvec4(1 * 1 * ivec3(true, -10.0, 1).z, log(float(3.25) * float(0.75)), float(int(4) >= 4), (int(1) * 1)));
attribute vec4 e;
attribute float f;
const bool g = 4 - 2 - (7) + ivec3(true, int(true), 6.0).b >= ivec2(ivec4(true, -9, -12, true).r, int(true) + int(6.0)).s;
attribute vec2 h;
attribute float i;
uniform mediump int j;
const bool k = -7 + int(int(7.0)) <= int(0);
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = atan(sin(sqrt(exp(vec4(l, 0, 0, j)))));
	if (k)
		if ((bvec3(j, int(g) * int(i), ivec2(i, 0).g)).p)
			b = vec4(exp((h)).s, ivec4(bool(g), f, int(c), float(false)).pt.t, 8.0 * 0.25 * tan(float(5.875) + -5.875), 7);
		else 
			b = e;
	else if (bool(d.s))
		v_color = sqrt(sin(exp(vec4(-8, 0.75, c, -9) + b)));
	else 
		v_color = a;
}
