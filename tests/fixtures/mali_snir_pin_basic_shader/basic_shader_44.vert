attribute vec4 dEQP_Position;
bvec4 d = (bvec4(true, 1.0, 0.5, true));
const bool e = float(-3) < float(-1.25);
const float f = 0.0;
const bool g = float(-1) < -1.75;
attribute float h;
uniform mediump int i;
const ivec2 k = ivec2(f, 1.75) - ivec2(f, 2.0);
const bvec4 l = (bvec4(g, true, g, 0));

void main()
{
	gl_Position = dEQP_Position;
	d = l.tqsp;
	int j = k.y;
	if (j < i)
		d = bvec4(i, h, true, e).bgra;
	d = bvec4(g, f, f, e).qspt;
}
