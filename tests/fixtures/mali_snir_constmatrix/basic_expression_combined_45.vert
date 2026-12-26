attribute vec4 dEQP_Position;
const float w = -4.75;
const float v = float(-4.5) + float(-2.5) + float(3.5) * 1.0;
const float s = -4.5;
const float t = -0.5 - 6.5 - 3.0 * float(-2.0);
float u = 15.5 + float(-8.0);
varying mediump float b;
varying mediump float d;

void main()
{
	gl_Position = dEQP_Position;
	b = w * 1.0;
	d = float((v));
	u = u + -3.0 + -3.0;
	b = b * -1.0 * u;
	u = 7.25;
	float r = t * -2.0 + float(s);
	float q = r - r;
	d = d - float(float(q));
}
