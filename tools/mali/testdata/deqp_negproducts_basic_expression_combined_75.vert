attribute vec4 dEQP_Position;
const float aa = float(8.75) * 1.5;
const float z = ((3.0));
const float y = 2.75 - 1.5;
attribute float t;
attribute float u;
attribute float v;
attribute float w;
const float x = float(2.75 - 2.0);
varying mediump float c;
varying mediump float d;
varying mediump float h;
varying mediump float p;

void main()
{
	gl_Position = dEQP_Position;
	c = aa;
	d = (float(7.0)) * -1.0;
	h = float(float(z));
	p = c - u + -6.0 * y;
	c = -4.0 * float(x) * float(-1.5);
	p = (p) * 2.0;
	float(w * float(v));
	float s = float(t) + float(u) + t;
	s = c;
}
