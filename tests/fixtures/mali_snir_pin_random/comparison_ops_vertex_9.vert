attribute vec4 dEQP_Position;
const float a = (float(1.75)) + -1.0;
uniform mediump vec4 b;
const int d = int(float(4.0)) - -1;
const int e = -6;
const vec4 f = vec4(6 + -5, (float(0.25)), float(6.25) - 6.0, float(-0.375) * 2.0);
const float g = (float(11.625) - float(5.5));
const int h = -58 * int(1);
const float i = (-14.0 + float(-4.0));
const float j = float(float(3) * -1.5);
const float k = (float(-12) * float(-0.25));
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = vec4(10.25, -1, 17, -13.5) + vec4(-6, -0.5, -6.5, 1.5) + (vec4(k, d, j, 5));
	v_color = (vec4(-7.5, 7, e, 11)) + v_color;
	v_color = vec4(k, g, 7.75, 21.25) * vec4(2, -2.0, -1.75, -0.5) + v_color;
	v_color = vec4(int(-13), float(-3.5), int(-4), -3) - vec4(float(-7), float(k), j, 1.5);
	vec4 c = vec4(i, h, 18, g) * f - vec4(e, int(-6.0), float(d), d);
	v_color = c - v_color + b * vec4(-1, a, -1.0, 1);
	v_color = v_color;
}
