attribute vec4 dEQP_Position;
attribute float e;
const bool f = int(3) < int(true);
attribute float g;
ivec2 h = (ivec2(-3.0, 0.25));
uniform mediump int i;
attribute float j;
varying mediump float b;

void main()
{
	gl_Position = dEQP_Position;
	b = vec2(j, 0.25).t;
	if (bvec2(i, f).t)
		-1;
	else 
		b = vec2(g, b).s;
	if (h != h)
		b = g;
	if (f)
		b = (e);
}
