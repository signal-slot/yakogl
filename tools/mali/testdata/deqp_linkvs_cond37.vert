attribute vec4 dEQP_Position;
attribute float ac;
const int ab = int(vec4(false, true, false, 4).w);
const int aa = -5;
attribute vec3 z;
const int q = 2;
attribute float r;
const float t = float(-1.5) * float(1.5) * -0.75;
const float s = -1.25 * float(2.0) + vec4(3, true, ab, false).s;
const float u = 1.25;
const bool v = ivec4(true, 3, q, true).g < 8 + aa;
float w = float(ab) * 0.25 * vec3(-2, -14, aa).s;
const int x = int(t > float(-4));
attribute vec2 y;
varying mediump float o;
varying mediump float m;
varying mediump float g;
varying mediump float f;
varying mediump float c;

void main()
{
	gl_Position = dEQP_Position;
	m = ac;
	g = vec4(q, ab, aa, v).yx.t;
	f = z.t + (-4.75);
	c = w - float(w) * float(1.25);
	o = y.t;
	w = float(int(2.0) * x);
	if (v)
		g = (float(1.25)) * (u);
	else 
	{
		o = t * 1.0 * s;
		f = m - (float(-3.0));
	}
	if (r + 0.001 >= (float(false)))
		g = float(q);
}
