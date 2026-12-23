attribute vec4 dEQP_Position;
const float j = exp2(2.0 * float(0.5));
const int i = ivec4(float(j), j, int(true), -1).q;
const float h = (3.25 + -3.0);
const int g = ivec4(j, 2.0, i, i).spt.p;
const float f = exp2(float(0.0)) * (-1.0);
const int e = (ivec4(f, f, i, i).s);
uniform mediump vec4 b;
const int c = int(6.0 + float(-8));
const vec4 d = log2(vec4(2.75, 4, 6, -2.75) * vec4(0.75, 1, h, -1.25));
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = vec4(-3, 2.0, 7, j) * vec4(0.25, i, e, h) * vec4(g, f, -0.5, e);
	v_color = d * vec4(0.5, 1, c, -1.5) + v_color.qstp;
	vec4 a = sqrt(exp(b));
	a = sqrt(v_color).wyzx;
}
