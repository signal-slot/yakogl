attribute vec4 dEQP_Position;
const bool m = vec4(3, -2.5, -3.5, false) == vec4(4, -1, -0.5, 4.0);
const float l = -2.5 + float(3);
const int k = ivec4(0, l, -14, true).x;
uniform mediump float j;
const float e = float(-0.75);
attribute float f;
const bool g = bool(float(l));
attribute vec4 i;
int h = int(float(-9));
varying mediump vec4 d;
varying mediump vec4 c;

void main()
{
	gl_Position = dEQP_Position;
	c = vec4(m, e, l, k) * vec4(2.25, 2.0, j, j);
	{
		d = i.grab;
		-12.4 - vec2(h, h).g;
	}
	if ((g))
		c = vec4(f, -1, -0.75, float(f));
	else 
		c = vec4(0, int(-1), e, 0.0);
}
