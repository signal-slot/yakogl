attribute vec4 dEQP_Position;
attribute vec4 n;
const int m = int(int(-7));
const int l = 1;
const int k = int(2);
const float e = 2.0;
float f = float(6) + float(0);
const float g = float(k) - 7.5;
int h = ivec2(10.75, k).x;
uniform mediump float i;
attribute float j;
varying mediump float b;
varying mediump vec4 a;

void main()
{
	gl_Position = dEQP_Position;
	b = -0.5;
	a = n - vec4(m, l, k, -3.75);
	if ((bool(j)))
		vec2(i, -3.2) + vec2(h, g) + vec2(0.25, f).ts;
	else 
		b = -2.5 + float(e);
}
