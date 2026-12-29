attribute vec4 dEQP_Position;
attribute vec3 y;
vec3 x = vec3(2.5, false, -0.375) * vec3(-0.5, -1.75, 2);
attribute float i;
uniform mediump int j;
const bool k = vec2(-3, 0) == vec2(1, 1);
int l = 1 + 3;
const float m = -1.2 - 2.5;
uniform mediump int n;
attribute float o;
int p = int(-14) - -7;
attribute float q;
const int r = 6 + int(-1.0);
int s = 9 + -8;
float t = -12.4 + -1.0;
ivec4 u = (ivec4(1.0, 2.5, 5, -4.0));
float v = vec2(k, 2).t;
uniform mediump float w;
varying mediump vec3 c;

void main()
{
	gl_Position = dEQP_Position;
	c = y * x;
	if (ivec4(w, l, v, -4) != u)
		vec4(float(t), t, bool(s), -5.1) + vec4(-0.5, r, q, o).qpts;
	else 
		c = vec4(i, p, o, false).yxw;
	if (false)
		c = c;
	c = vec3(o, n, m) - vec3(k, l, k);
	c = vec3(i, j, i).spt;
}
