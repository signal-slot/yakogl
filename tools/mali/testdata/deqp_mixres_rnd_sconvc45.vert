attribute vec4 dEQP_Position;
vec4 s = vec4(float(-1.375), 1.5, float(1.75), int(-8)) * (vec4(-1.25, -1.0, 1, -0.25));
const float t = float(int(float(3.0)));
const float u = (float(3.125)) * -1.0;
int v = int(float(-5.5) - float(0.5));
const int w = 3;
varying mediump float b;
varying mediump float e;
varying mediump vec4 h;
varying mediump float m;
varying mediump vec4 n;
varying mediump float p;

void main()
{
	gl_Position = dEQP_Position;
	b = -0.5;
	e = 8.0 - 7.5 + (float(4));
	h = (vec4(-5.5, -1.5, -1, 10.5)) - vec4(int(-6.0), -3, -5, float(6.0));
	m = -8.875;
	n = vec4(true, -1, m, 4.6) * vec4(true, 1, 2.0, -1) - vec4(float(5), b, m, v);
	p = float(9) * 1.0 + (b);
	vec4 r = vec4(-5, w, v, u) + h - vec4(0.25, t, -4.5, -3) * s;
	h = r;
}
