attribute vec4 dEQP_Position;
const int n = ivec3(-6, -7, -1.0).brg.r;
attribute float m;
int a = ivec3(true, float(n), float(-6.75)).b;
const int b = ivec2(true, 4.0).y - (3);
const float d = vec2(false, 6).g + float(int(-6));
const bool e = (bool(b));
attribute float f;
const bool g = (false);
const float h = exp(-0.875);
attribute float i;
uniform mediump int j;
const ivec2 k = ivec2(-14, n) - ivec2(-2.0, e) + ivec2(5.0, n) * ivec2(e, b);
attribute float l;
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = vec4(exp(m), (n), exp2(m), -2.5 * 0.5);
	v_color = vec4(int(i), l, l, l) * v_color.xzwy;
	a = (int(-1.0)) * int(1.0);
	ivec2 c = k - ivec2(j, a) + ivec2(i, i).rg;
	v_color = vec4(a, 1, 0.75, -2).wyxz.zxyw;
	v_color = vec4(h, g, d, f) * v_color * vec4(-1, 1, e, bool(d));
	a = c.x * (int(b));
}
