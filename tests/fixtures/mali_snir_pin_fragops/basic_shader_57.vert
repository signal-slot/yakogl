attribute vec4 dEQP_Position;
ivec4 e = ivec4(0, true, -2.25, -3.25) + ivec4(true, -3, -2.75, -9.5);
ivec4 f = ivec4(10.25, -13, true, -12).bgra;
const bool g = -3 >= int(-4.0);
uniform mediump int h;
const int i = ivec2(g, 2.0).t;
const int j = int(-5.0) - -7;
ivec4 k = ivec4(6, -8.5, i, 1) - ivec4(i, -12, -8.5, 3.0);
uniform mediump ivec4 l;
uniform mediump int m;
uniform mediump int n;

void main()
{
	gl_Position = dEQP_Position;
	if (int(n) >= m)
		e = l + k;
	if (j > i)
		e = ivec4(bool(g), float(h), float(12), float(7.0));
	if (g)
		e = (f);
}
