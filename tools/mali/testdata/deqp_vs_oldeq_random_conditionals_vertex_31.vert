attribute vec4 dEQP_Position;
attribute float a;
attribute float b;
attribute float c;
attribute vec3 d;
const int e = -8;
int f = int(int(float(4)));
uniform mediump int g;
const bvec2 h = bvec4(1.0, 1, true, 0.75).xwz.rb;
attribute float q;
const int p = (int(15) * 1);
float o = 10.25 - (float(7.5));
attribute float n;
float m = (vec2(-12, e).x);
float l = float(-19) + float(-2) - float(-36) * 0.25;
int k = (int(-10.25) * int(1.0));
const bool j = ivec4(-3.0, 5, 2.0, -2).bag != ivec3(2.0, -2, 8.5) * ivec3(1.0, true, 1);
uniform mediump float i;
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = vec4(float(p), -7, float(a), float(-25.375)) * vec4(-0.75, float(q), -1, c);
	{
		if (vec3(j, q, p).g <= float(o) - n + 0.001)
			v_color = vec4(float(m), l, f, k).grab;
		if (bool(bvec3(j, j, i).p))
			f = f;
	}
	if (h.s)
		v_color = (v_color).rabg;
	v_color = vec4(g + int(f), e + 4, d.z, c);
	v_color = (vec4(a, b, false, int(a)));
}
