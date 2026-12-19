attribute vec4 dEQP_Position;
attribute vec4 i;
const int a = 1 * int(true) + int(int(-1.0));
attribute float b;
attribute float c;
const int d = ivec4(a, a, true, true).zxy.r;
int e = int(true) * d - int(float(7));
int g = 3;
attribute float h;
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = i;
	int f = ivec2(true, h).y - int(g);
	v_color = vec4(f - d, (e), v_color.g, -4 * d);
	v_color = asin(vec4(c, c, b, -0.0)) * tan(vec4(a, 1.0, 0, -0.375));
}
