attribute vec4 dEQP_Position;
const bool a = ivec4(3, -2, -4, 0).zwxy == ivec4(-3, true, true, -2) + ivec4(4.75, 1.0, 3, 5);
attribute float b;
const int c = int(-8.0 * 0.75);
const bool d = bool(1.0);
const int e = ivec2(1.0, d).r + int(a);
const float f = (-8.0 - float(-3.5));
attribute float g;
int n = int(e) + int(5.0) - int(0.25) * int(1.0);
int m = 4;
const int i = int(-8) * 1 * int(int(1));
uniform mediump int j;
const bool k = vec2(0.5, -0.5).xy == vec2(0.5, -0.5);
attribute vec4 l;
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = vec4(m, -0.75, -9.75, 5.0) - vec4(-1, -4.0, -3.5, b) + vec4(-5.25, 8.0, -2.5, c).sptq;
	{
		if (d)
			v_color = v_color;
		else 
			v_color = v_color;
		vec4 h = (vec4(n, g, m, b)).tspq;
		v_color = vec4(float(2.625), 1, float(0.5), float(true)) * v_color.yzwx;
		{
			h = (h.bgra);
			h = (l.psqt);
			h = vec4(k, j, j, g) * v_color - vec4(float(true), i, float(b), float(c));
		}
	}
	v_color = vec4(g + f, 1 > e, (int(d)), vec3(c, b, a).b);
}
