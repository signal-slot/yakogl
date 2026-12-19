attribute vec4 dEQP_Position;
const vec4 o = vec4(-4.125, 5.5, -30.0, 6.0) * vec4(0.75, 1.0, 0.25, -1.75) + vec4(3.0, float(-8.0), 8.0, 4.5);
attribute vec4 p;
attribute float q;
attribute float t;
varying mediump vec4 c;
varying mediump vec4 j;

void main()
{
	gl_Position = dEQP_Position;
	j = (vec4(7.5, -0.5, float(-3.0), float(10.0)));
	c = j;
	c = vec4(float(-2.375), float(0.25), float(3.375), float(2.5)) * vec4(float(-2.0), 1.0, -1.5, 0.25);
	j = j - vec4(4.0, 8.0, 1.5, 5.0) - vec4(float(4.5), -7.5, float(-3.0), float(6.0));
	c = c * j * (vec4(1.5, -1.0, -0.5, -2.0));
	j = vec4(float(-3.75), -1.375, float(4.625), float(-2.875)) - (vec4(q, 6.0, 0.5, -5.0));
	float s = float(float(4.0)) * (float(-0.25));
	j = j * (vec4(1.75, s, 1.75, -1.75));
	float r = t + float(t) + float(s);
	vec4 n = vec4(float(float(r)), -6.0, (q), float(q));
	n = p - o - n;
}
