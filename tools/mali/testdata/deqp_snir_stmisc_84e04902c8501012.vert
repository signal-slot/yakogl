attribute vec4 dEQP_Position;
const int b = ((int(-1)));
attribute float c;
const float d = 0.75;
const float e = (-3.4);
const int f = int(12.0) + 5 + 6;
const bool g = bool((1));
attribute float h;
const bool j = bvec3(true, bool(1), d).t;
uniform mediump int k;
attribute float l;
uniform mediump float m;
attribute float n;
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = vec4(m, int(n), int(k), m) * vec4(2, -1.25, int(g), int(k));
	v_color = exp(log2(vec4(l, 3, l, l)));
	v_color = (log(v_color));
	vec4 i = v_color;
	i = sqrt(exp2(vec4(l, false, k, j)));
	v_color = log(exp2(v_color));
	vec4 a = log(exp2(v_color));
	v_color = vec4(h, g, f, e) * vec4(d, c, -0.75, -1) * (vec4(0.25, b, 0.25, -1.0));
	v_color = a;
}
