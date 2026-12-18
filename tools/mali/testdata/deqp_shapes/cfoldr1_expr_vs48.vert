attribute vec4 dEQP_Position;
attribute float a;
attribute float b;
const vec4 d = vec4(3.75, 6.75, 13.625, 9.125) + vec4(-7.0, -2.0, -5.5, -5.0) + vec4(-0.125, 10.0, 5.0, -4.0) * vec4(2.25, -0.5, -1.5, 1.0);
attribute float e;
float f = float(-1.125) * float(1.5) * 0.5;
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = vec4(b, -1.0, f, e);
	vec4 c = v_color;
	v_color = d * c * (vec4(-0.25, b, a, a));
}
