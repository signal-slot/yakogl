attribute vec4 dEQP_Position;
const float p = -0.25;
const float o = 2.0;
const float n = (4.5 + float(-5.5));
const float h = (float(4.0));
const float i = (float(float(7.5)));
float j = ((float(-2.5)));
const float k = float(float(11.0) + -2.5);
const float l = (10.5 + -2.5);
const float m = float(float(1.0) * float(1.0));
varying mediump float a;
varying mediump float b;
varying mediump float e;

void main()
{
	gl_Position = dEQP_Position;
	a = p * o * n;
	b = float(1.0);
	e = float((float(j)));
	b = b * float(float(m));
	j = float(l);
	j = float(float(k) - float(j));
	e = i + float(e) - (5.75);
	a = h * a;
	a = float(float(a)) * float(-0.25);
	float g = float(float(a));
	g = -2.0 * (float(g));
}
