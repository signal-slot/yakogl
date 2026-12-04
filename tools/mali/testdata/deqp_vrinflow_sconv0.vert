attribute vec4 dEQP_Position;
const float v = float((4.5));
const float u = float(-8.0) + 0.5 + float(-1.0) * -1.0;
const float t = float(12.5) + -6.5 + float(1.75) * float(-1.25);
const float s = (float(-7.25)) * float(0.25);
uniform mediump float n;
const float o = -0.0 * float(-0.75) * (0.75);
const float q = float(-3) * -1.0 + (float(5.0));
uniform mediump vec4 r;
varying mediump vec4 c;
varying mediump float d;
varying mediump float e;
varying mediump float g;

void main()
{
	gl_Position = dEQP_Position;
	c = (vec4(10, 7.0, 7.0, 8.5)) - (vec4(v, u, 3.0, 5.5));
	d = ((t));
	e = float(float(-5.25)) - 0.875 * s;
	g = (float(4.5) - float(n));
	vec4 p = r;
	p = p - vec4(-7.0, q, n, -8) + vec4(0, int(-2.0), -6.0, float(g));
	g = o * n;
}
