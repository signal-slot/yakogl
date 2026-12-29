attribute vec4 dEQP_Position;
const float a = 1.75 + -1.0 - 1.5;
const float b = (float(float(-1.75)));
attribute vec4 c;
const float d = 1.25 + (float(-1.5));
const bool e = ((bool(true)));
float f = 1.25 - (8.0);
const float g = (a) - (b);
const int h = -8;
const float i = (-6.25 + 1.0);
attribute vec4 k;
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = vec4(5.0 * 1.0, 4.75, 22 + 2, 26.0);
	vec4 j = (vec4(2.25, 2, d, f) * k);
	j * (vec4(0, i, -4.75, h) - vec4(g, -6, -4.5, f));
	v_color = v_color * vec4(e, 1.0, -0.25, d) - c * vec4(0.25, 0.25, b, a);
}
