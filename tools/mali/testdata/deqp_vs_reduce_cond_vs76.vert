attribute vec4 dEQP_Position;
vec4 a = vec4(-1, false, -0.0, 0).zyxw * vec4(0.25, 0, -2, -3).pstq;
uniform mediump float b;
const int c = int(vec2(0.5, 2).g);
attribute float e;
const float f = (float(13) + -7.0);
const vec4 g = vec4(-3.0, -23.5, 2.5, -2.5) + vec4(3.5, 5.5, -3.5, 4.5) - (vec4(-3.0, -3.5, 1, 2.5));
const bool h = bool(1);
int i = int(9.0) * int(1.0) + (-8);
uniform mediump int j;
const int k = (int(-7) + int(4));
attribute float l;
float m = float(c * int(1));
const bool n = ivec3(f, f, h) * ivec3(1.0, true, 1.0) == ivec3(c, true, f).pst;
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = vec4(-1.5, 4, 1.5, b) + vec4(l, -0.5, -7, i) + (vec4(5, -3.5, f, 1.0));
	if (ivec2(true, i).t < 3 * i)
		i = c - j - int(float(3));
	else if (-1 * i < int(-6.0) + 5)
		m = float(int(6.0)) - (float(3.75));
	float d = 3.5 * -2.0 + float(0.375) * float(0);
	if (vec4(j, b, -2, m).pt == (vec2(-1.25, c)))
		if (n)
			(float(-2) + m) <= (l * -0.5) + 0.001;
		else 
			k + j * i != int(i) * 1;
	else if (h)
		a = g - vec4(f, -8, e, 0) - (vec4(-3.5, d, c, b));
	else 
		v_color = a;
}
