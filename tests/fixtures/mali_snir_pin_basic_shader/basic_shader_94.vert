attribute vec4 dEQP_Position;
uniform mediump ivec3 d;
const float e = float(11);
float f = (e);
const int g = (3);
bvec3 h = (bvec3(0.75, 0, true));
const bool i = false;
const bool j = ivec3(1, -1.0, 1) == ivec3(1, -1.0, 1.0);
attribute float k;
const int l = int(6) + -5;
const ivec3 m = ivec3(true, true, l) - ivec3(12, e, 1.0);
float n = float(1) * float(l);

void main()
{
	gl_Position = dEQP_Position;
	if (j)
		n = float(bool(n));
	ivec3 c = m - ivec3(l, k, -3);
	h = (bvec3(j, true, i));
	if (g <= 3)
		c = ivec3(f, e, -3.0) + d;
}
