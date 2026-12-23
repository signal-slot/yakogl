attribute vec4 dEQP_Position;
const int b = (-4 + 5);
const bool c = bool(7 - int(7.0));
uniform mediump int d;
const bool e = bool(tan(float(0)));
attribute vec4 f;
const vec4 g = (vec4(4.0, 13, 2.0, -4.5)) + vec4(-8.0, -4.0, 2.5, 4).yxzw;
uniform mediump vec4 h;
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	-4.75;
	v_color = vec4(-2.0, 7.5, 10.5, 4.0).zwyx;
	v_color = v_color.gbra + vec4(-7.5, -2.5, -4, -4.5).brga;
	v_color = vec4(1.5, c, 13.0, -9).grab + v_color;
	v_color = (v_color).ragb;
	vec4 a = h - g - f;
	vec3(c, e, d).rgb.pst * (tan(vec3(c, -0.625, b)));
	v_color = sin(a - v_color);
}
