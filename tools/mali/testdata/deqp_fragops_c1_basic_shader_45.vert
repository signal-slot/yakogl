attribute vec4 dEQP_Position;
const float n = (3.5);
uniform mediump float m;
vec4 g = (vec4(0, -1, -1, 5.0));
vec4 h = (vec4(-2.5, 1.25, true, -3.75));
vec4 i = vec4(1, 0.25, -2, 0).brga;
const vec4 j = vec4(-3, 1.25, 1, -4).stpq;
int k = (int(-0.25));
int l = int(2.0) + int(-1.75);
varying mediump float b;
varying mediump vec4 e;

void main()
{
	gl_Position = dEQP_Position;
	b = n - m;
	e = i.spqt;
	if ((bool(l)))
		i = e;
	if (int(true) < k)
		i = j;
	else 
		e = h + g;
	e = e;
}
