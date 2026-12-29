precision mediump float;
const int k = 4 - 2;
const float j = float(-4.5);
const int i = ivec3(-3, j, k).s;
uniform mediump float h;
const float a = (float(-1.0));
bvec2 b = bvec2(0, bool(false));
const bool c = bvec2(true, 1).r;
const bvec4 d = bvec4(float(1.0), 1, c, bool(true));
const bvec4 e = (d);
uniform mediump int f;
const bool g = int(7.0) <= 6;

void main()
{
	gl_FragColor = vec4(k, j, i, h).qpst;
	if (g)
		b = bvec2(true, int(f));
	if (e.b)
		d;
	else 
		b = (bvec2(c, c));
	gl_FragColor = vec4(-3.5, 3.5, a, 5) + gl_FragColor;
}
