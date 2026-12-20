attribute vec4 dEQP_Position;
const bool a = float(5.25) - float(2) + 0.001 >= 8.25 - 3.0;
attribute float b;
const int c = -7;
const bool d = (bvec3(0.5, true, 1)).p;
const int e = int(-2.0) + 0 + ivec3(-11, c, 3.0).p;
const float f = float(float(-11.0)) + 6.5;
attribute float g;
const float n = vec4(true, -8.0, e, a).rgab.y;
attribute float m;
vec4 h = (vec4(e, 7, false, 4.05)).stqp;
const int i = -6 * e - 2 * int(1.0);
uniform mediump int j;
const bool k = 5.0 - float(4) > -2.25;
attribute vec4 l;
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = (vec4(6.0, -2.5, 6, m) + vec4(c, 1.5, -7.0, 0.5));
	{
		v_color = vec4(-10.5, -0.5, 0.75, -2) - vec4(-7.5, -5.5, -5.0, 2.5) - vec4(2.75, -4.0, -4.0, n) * v_color;
		if ((bool(float(m))))
			v_color = v_color;
		v_color = vec4(int(2), int(true), 0.5, true) * v_color.gbar;
		{
			h = (h.zyxw);
			h = (l.brag);
			h = vec4(k, j, j, g) * v_color - vec4(float(true), i, float(b), float(c));
		}
	}
	v_color = vec4(g + f, 1 > e, (int(d)), vec3(c, b, a).p);
}
