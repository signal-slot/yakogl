attribute vec4 dEQP_Position;
float x = vec3(2.5, 10, -1.75).b;
uniform mediump float w;
attribute float v;
const int r = int(9) + int(8.25);
const bool s = true;
const bool t = s;
const bvec3 u = bvec3(bool(s), bool(s), bool(true));
varying mediump float h;
varying mediump float o;

void main()
{
	gl_Position = dEQP_Position;
	h = -0.25 * x;
	o = w - v;
	if (u.z)
		h = vec4(t, t, s, r).g;
}
