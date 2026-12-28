attribute vec4 dEQP_Position;
const float u = 2.5;
attribute float o;
const float p = -3.5 - float(2.0);
const float r = (float(-2.25)) + 3.5;
attribute float s;
const float t = (float(7.0)) - (float(6.0));
varying mediump float d;
varying mediump float g;
varying mediump float i;
varying mediump float l;

void main()
{
	gl_Position = dEQP_Position;
	d = (-6.0 - s);
	g = (u - float(-0.5));
	i = -5.0;
	l = -6.5 * t;
	float q = float(s) - float(o);
	q = float(-9.125) * r - float(float(d));
	d = p;
	l = float(-1.25) * o;
}
