attribute vec4 dEQP_Position;
attribute float a;
attribute float b;
uniform mediump float c;
uniform mediump vec4 e;
attribute float f;
attribute float g;
attribute vec4 h;
uniform mediump float i;
const float j = float(8.5) * 1.0 + (float(-4.5));
const float k = float(-1.5);
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = vec4(-1.0, 1.0, float(float(-1.0)), float(-7.0) + 8.0);
	v_color = vec4(-1.0, -1.0, -1.25, j) * vec4(-2.0, 1.0, a, -0.5) * v_color;
	(ivec2(-8, -7) * ivec2(1, 1)) * (ivec2(int(1), 1));
	v_color = (vec4(g, 6.0, k, k)) * (v_color);
	vec4 d = (vec4(-6.0, j, i, -2.5) + v_color);
	v_color = h - (vec4(f, g, f, c));
	v_color = e * d * (vec4(c, -1.0, b, a));
}
