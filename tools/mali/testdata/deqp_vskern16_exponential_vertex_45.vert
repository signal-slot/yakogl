attribute vec4 dEQP_Position;
vec4 a = vec4(float(5.75), float(-13.75), int(-1.0), -3.75) - vec4(3, -8, -2.25, float(-0.5));
attribute float b;
float c = log2(35.25) * -1.25;
const float d = vec4(-8.25, -1, -4.75, false).rb.s;
attribute float e;
const float f = float(11.5) * float(-0.5) + float(4.5);
const float g = float(-14) + float(-2.5) + vec4(6.5, false, true, true).r;
const float h = vec3(9.0, false, -14.25).p + sqrt(float(2.25));
const bool i = ((true));
float j = inversesqrt(sqrt(float(16.0)));
attribute float k;
const int l = int(7) - 4 - 8 * int(1);
float m = 4.25 + vec2(h, -5).g;
const int n = -14 + int(int(7.0));
int o = ivec2(i, -3.75).g + (int(i));
int p = ivec3(l, 5, i).y * ivec4(i, f, 1, n).z;
int q = -1 + int(2.0) * int(i);
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = vec4(n, 13.2, 9.35, -10.5) - vec4(p, 2, true, q) - vec4(g, 9.25, 9.75, 5.5) * vec4(j, k, m, -1.0);
	q = int(exp2(2.625));
	v_color = (v_color - vec4(l, q, p, i));
	m = float(n) + 5.0 - vec4(o, -7, n, m).x;
	j = vec4(l, i, -7.0, k).bgra.r;
	v_color = vec4(i, h, float(-6.25), int(g)) - vec4(-6.75, f, e, d).yzwx;
	c = exp(b) + (float(c));
	v_color = exp2(vec4(0.75, -8.25, b, -4) - a);
	v_color = sqrt(sqrt(v_color));
}
