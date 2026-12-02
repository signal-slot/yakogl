precision mediump float;
varying mediump vec4 n;
varying mediump float m;
const float l = float(float(3.25)) - 2.0 * float(-1.0);
const vec4 k = vec4(-2.5, -2.5, 4.0, -2.25) - vec4(-4.0, -4.5, 8.0, 5.5) + (vec4(-3.5, -1.0, 2.5, 7.0));
const int a = 1;
const int d = (int(8)) + -7;
uniform mediump int e;
int f = a;
int g = (-10) * int(1);
int h = int(-5) - int(3);
int i = int(4) - int(1) + 3;
const int j = 6 + int(-7) - int(-1) * d;

void main()
{
	gl_FragColor = n - vec4(-1.0, -6.0, m, l) * k;
	int c = (j + int(i));
	int b = int(e * 1);
	f = h * int(f) * (int(1));
	ivec4(g - int(f), e * d, int(c), b * 1) * (ivec4(int(a), int(a), int(1), 1));
}
