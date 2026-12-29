attribute vec4 dEQP_Position;
attribute float y;
float q = vec3(-7, -10, true).r;
attribute float r;
const bool s = (bool(1));
float t = float(-3.75) + float(4.75);
bvec4 u = bvec4(s, bool(0), bool(s), int(1));
float v = float(float(1));
const bool w = bvec2(1, false).s;
uniform mediump int x;
varying mediump float d;

void main()
{
	gl_Position = dEQP_Position;
	d = y;
	if (r < float(x))
		u = bvec4(int(w), int(w), v, 1.0);
	else 
		q = vec4(t, s, s, r).r;
}
