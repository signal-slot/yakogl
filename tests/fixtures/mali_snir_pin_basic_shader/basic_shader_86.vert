attribute vec4 dEQP_Position;
bvec3 l = (bvec3(0, 1, 0));
attribute float m;
const int n = 1 * int(true);
const bool o = float(3.75) <= float(false) + 0.001;
const bool p = bvec3(0.0, o, false).z;
attribute float q;
const bool r = int(n) < int(1.5);
const bvec3 s = (bvec3(0.75, n, n));
const bool t = float(0.25) + 0.001 >= float(false);
const bvec3 u = bvec3(0.25, 0, n);

void main()
{
	gl_Position = dEQP_Position;
	l = (u);
	if (float(t) < float(1))
		l = s;
	else 
		l = (bvec3(1, r, q));
	if (bool(int(p)))
		l = (l);
	if (o)
		l = bvec3(bool(true), float(n), m);
}
