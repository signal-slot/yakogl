attribute vec4 dEQP_Position;
const bool r = (bool(1));
const bool q = float(1) <= 1.5 + 0.001;
const int p = -1;
const bool o = bvec2(1, 0).g;
const int k = -8;
uniform mediump float l;
const float m = -0.25 * float(p);
attribute float n;
varying mediump float i;
varying mediump vec4 d;

void main()
{
	gl_Position = dEQP_Position;
	d = vec4(r, q, p, o).pstq;
	d = vec4(n, m, 0.5, l) * d;
	i = float(k);
	i = i - float(true);
}
