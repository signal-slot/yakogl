attribute vec4 dEQP_Position;
attribute float t;
const float s = 7.5;
attribute float r;
const float q = float(9.25) + float(0.0) * float(0.5);
attribute float p;
const float o = (float(9.0) + float(-4.5));
attribute vec4 n;
const float m = -0.75 + -7.5 + 2.0;
varying mediump vec4 b;
varying mediump float c;
varying mediump float d;
varying mediump float e;
varying mediump float f;
varying mediump float g;
varying mediump vec4 h;

void main()
{
	gl_Position = dEQP_Position;
	b = vec4(float(t), -0.25, t, t) * vec4(float(p), float(p), r, float(t));
	c = 4.25 - float(float(s));
	d = 8.0 * -1.0;
	e = float(0.5);
	f = r;
	g = (float(-0.875) * -1.0);
	h = vec4(8.0, -8.5, 15.5, q) + vec4(p, o, d, -6.0) - n * vec4(1.0, -0.25, 1.25, -0.25);
	d = m;
}
