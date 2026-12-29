attribute vec4 dEQP_Position;
const bvec4 e = bvec4(1, int(0), 0, false);
const bool f = (bool(true));
const bvec3 g = (bvec3(f, 0, 1));
vec2 h = (vec2(true, -7.25));
vec2 i = vec2(-10.25, -9) + vec2(-1.0, -2.1);

void main()
{
	gl_Position = dEQP_Position;
	h = i;
	bvec3 d = g;
	d = d.rbg;
	if (f)
		d = e.qtp;
}
