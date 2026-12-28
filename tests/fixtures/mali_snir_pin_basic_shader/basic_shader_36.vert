attribute vec4 dEQP_Position;
attribute float y;
attribute vec4 x;
float w = float(0.625) * float(-3);
int v = int(float(-13.0));
bvec2 p = (bvec2(1, 1));
const bool q = ivec2(5.5, true) == ivec2(6.0, true);
float r = vec3(-4, false, 0.5).b;
attribute float s;
uniform mediump int t;
float u = float(float(3.25));
varying mediump vec4 o;
varying mediump float b;
varying mediump vec4 f;
varying mediump vec4 l;

void main()
{
	gl_Position = dEQP_Position;
	o = vec4(3, r, 0, t).arbg;
	b = (y);
	f = x;
	l = (vec4(-3.85, u, w, v));
	if (u != float(t))
		f = vec4(int(0), float(s), 2.25, float(r));
	if (bool(q))
		b = float(b);
	if (q)
		p = p;
}
