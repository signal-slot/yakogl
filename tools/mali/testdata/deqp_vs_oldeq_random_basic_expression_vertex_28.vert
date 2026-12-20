attribute vec4 dEQP_Position;
const vec4 a = vec4(0.5, 0.25, 10.5, -2.5) - vec4(-7.0, -4.0, 4.0, 0.75) + vec4(-6.0, 4.5, 24.75, -2.0) * vec4(1.25, -1.0, -0.25, -2.0);
attribute float b;
const float c = float(1.5) + (0.0);
attribute float d;
const float e = (float(-10.5) - float(-5.5));
attribute float f;
attribute vec2 g;
uniform mediump float h;
attribute vec2 j;
const float k = -3.75 + -1.75 * float(-2.0);
attribute float n;
attribute float o;
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = (vec4(-0.375, 2.5, -26.0, -3.25) * vec4(-2.0, -1.0, 1.75, c));
	float l = float(0.25);
	float m = ((float(-2.0)));
	v_color = v_color * vec4(m, c, l, c) - (vec4(o, n, m, l));
	float i = 38.25 * k * (-0.75);
	i = float(float(h) - i);
	(j + vec2(i, h)) * ((g));
	v_color = vec4(f + e, d + 5.5, (c), b);
	6.75;
	v_color = (a) * v_color;
}
