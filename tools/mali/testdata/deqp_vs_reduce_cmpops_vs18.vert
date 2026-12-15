attribute vec4 dEQP_Position;
const bool a = ivec2(int(-1), float(1)) == ivec2(1.0, 2.0) + ivec2(-2, -1);
uniform mediump int b;
const bool c = 2.5 - float(1.5) > 2.75;
attribute float d;
uniform mediump float e;
uniform mediump int g;
int h = -3 - -3 * 1;
attribute vec4 j;
attribute float k;
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = (vec4(-1, -0.125, -1.25, h) * vec4(0, 2, -1.75, -1.75));
	h = int(bool(c));
	vec4 i = vec4(-11, e, g, -2.5) - vec4(0, d, -8, 2) - vec4(-4.625, d, 4, c) * vec4(1.25, -0.5, 1.25, h);
	h = (int(k) + int(e));
	vec4(float(7), k, (-18), float(a)) + i;
	i = j;
	vec4 f = i;
	v_color = f * v_color;
	f = vec4(float(h), b * b, (g), b);
	v_color = (v_color) - (vec4(a, e, b, d));
	v_color = (vec4(bool(c), b, float(a), true));
}
