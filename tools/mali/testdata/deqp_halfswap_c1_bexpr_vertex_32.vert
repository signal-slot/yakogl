attribute vec4 dEQP_Position;
attribute float a;
const float b = -2.25 - 1.0 + 1.5 * 2.0;
attribute float c;
const float d = (float(4.5));
attribute float f;
const float g = float(6.75) - float(5.0) - float(float(2.5));
ivec4 h = ivec4((int(13)), -7 * int(-4), int(-14) * int(7), (int(5)));
int i = int(-9 - int(5));
const int j = int(int(6)) - int(int(5));
int k = (int(-14)) + int(5) * int(1);
int l = 3;
uniform mediump int n;
int o = int((j));
uniform mediump int p;
uniform mediump int q;
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	int m = int(int(-1)) - n;
	h = (ivec4(q, q, p, l) - ivec4(-15, m, o, n));
	m = (k);
	l = int(int(int(m)));
	h = ivec4(l, int(int(k)), k * j, int(i) - int(i));
	float e = 4.75;
	v_color = vec4(float(g) * f, e - float(d), c, b * a);
}
