attribute vec4 dEQP_Position;
vec4 r = vec4(8, -4, 2.5, -0.5).yxzw;
attribute float q;
const float g = vec2(8.5, 2.5).t;
const float i = float(-1) * 1.0;
const vec4 j = vec4(-0.25, -1.0, 1.25, -0.25).wxzy;
attribute vec4 k;
const int m = (0);
uniform mediump int n;
const float o = (float(-5.5));
const bool p = float(10) + 0.001 >= float(5);
varying mediump vec4 e;
varying mediump float c;

void main()
{
	gl_Position = dEQP_Position;
	e = r.ragb;
	c = q;
	if (p)
		c = 4.0 + float(o);
	else 
		e = (e);
	int l = (int(n));
	int h = 8 + m;
	if (int(l) > int(h))
		e = k * j;
	else 
		e = vec4(float(-4), int(i), h, g);
}
