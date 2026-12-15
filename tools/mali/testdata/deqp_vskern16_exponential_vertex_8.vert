attribute vec4 dEQP_Position;
uniform mediump float a;
const bool b = bvec3(false, float(1), 1).g;
attribute float d;
attribute vec4 e;
int f = 2;
const float g = float(7) * -1.5;
const float h = vec4(g, -10.6, b, b).t + vec3(false, 1.5, b).y;
int j = (ivec2(b, true).y);
uniform mediump float k;
uniform mediump int l;
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	j = int(int(l) + 2);
	float i = log(float(k) - float(j));
	int c = int(float(i)) + (f);
	v_color = vec4(h, c, g, f) - e - vec4(d, float(a), int(d), int(c));
	v_color = (v_color).rabg;
	v_color = log2(exp2(vec4(true, 1, b, a)));
}
