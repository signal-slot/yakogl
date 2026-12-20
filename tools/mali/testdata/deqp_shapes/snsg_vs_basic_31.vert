attribute vec4 dEQP_Position;
const vec4 f = vec4(3.5, -6.5, 7.5, -2.5) + vec4(-3.0, 6.5, -7, 3.5);
const bool g = float(-3) != float(-3);
attribute float h;
uniform mediump int i;
const int j = ivec2(-1, 2.0).y;
attribute float k;
const int l = int(0) - j;
uniform mediump ivec4 m;
uniform mediump int n;
attribute float o;

void main()
{
	gl_Position = dEQP_Position;
	bool e = int(o) <= int(o);
	e = bool(n);
	if (m != ivec4(l, 1.5, k, j))
		e = ivec2(i, true) != ivec2(h, j);
	else 
		e = int(true) > i;
	if (int(h) <= -2)
		e = g;
	else 
		e = f == f;
}
