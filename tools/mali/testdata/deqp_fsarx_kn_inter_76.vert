attribute vec4 dEQP_Position;
const float s = -6.0 - float(-2.5);
const int r = int(-4.0) + 1;
attribute float q;
const bool j = true;
const bool k = j;
uniform mediump ivec3 l;
vec4 m = vec4(-1.5, -3.5, 2, -1.0) * vec4(-2, 1, -1.75, 3.0);
attribute vec4 n;
vec4 o = vec4(-3.0, 0, -1.5, 0.75).wzxy;
uniform mediump int p;
varying mediump vec4 i;
varying mediump float b;
varying mediump float d;

void main()
{
	gl_Position = dEQP_Position;
	i = m - vec4(3.0, s, s, r);
	b = q;
	d = float(p);
	if (int(p) == p)
		m = o * n;
	else 
		(l * ivec3(true, k, j));
}
