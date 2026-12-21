attribute vec4 dEQP_Position;
const int a = ivec3(-5.75, 0, true).spt.y;
int b = ivec4(float(-1.75), float(5.5), true, int(a)).x;
float c = vec4(3.0, a, a, -1).qpts.r;
uniform mediump vec4 d;
attribute float e;
attribute float f;
float g = float(float(-9) + float(7.75));
const bool i = ivec2(-1.0, false) * ivec2(true, 1.0) == ivec2(-1, 0) * ivec2(1.0, 1);
attribute float j;
attribute vec3 k;
uniform mediump int l;
int m = int(float(a)) * (int(1.0));
const int n = int(-8) * int(a) - int(int(-4.0));
int o = (a - n);
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = vec4(float(c), (o), float(12) + f, b > int(i));
	v_color = vec4(o + n, (float(f)), m == int(l), i);
	if (k.x != float(g) + float(j))
	{
		int h = a + ivec4(-3, b, a, i).p;
		h = ((b));
		g = float(e > c);
	}
	else 
	{
		g = (1.75) - float(float(3));
	}
	if (bool(int(1)))
		if (6.25 * f <= e + 0.001)
			v_color = (d) * vec4(0, c, b, a);
}
