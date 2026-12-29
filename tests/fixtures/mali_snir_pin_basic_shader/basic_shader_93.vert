attribute vec4 dEQP_Position;
float l = float(-13) + float(6.5);
vec4 k = vec4(int(-4), 4, -5, 2.5);
vec4 e = (vec4(-2.25, true, true, false));
attribute float f;
attribute float g;
attribute float h;
const float i = 3.75 - float(2.5);
const int j = ivec2(i, -2.0).t;
varying mediump vec4 a;

void main()
{
	gl_Position = dEQP_Position;
	a = vec4(-2, 1.5, 10.5, l) + k;
	e = vec4(3.0, -4.5, g, -3) * vec4(j, -1.25, -1, i);
	h > vec2(g, f).y;
	e = a;
}
