attribute vec4 dEQP_Position;
const bool v = bvec4(false, 1, 1, 0.5).y;
const int u = int(4.0);
const vec4 l = vec4(-3.75, 2.25, 2, -2.5) + vec4(4.0, -0.5, -4, 0.5);
const float m = float(7.5) + float(-1.5);
const float n = -3.875;
attribute vec4 o;
attribute vec4 p;
const float q = -4.5 + float(5);
const float r = float(19) - 5.0;
const int s = -3 * int(1);
attribute vec4 t;
varying mediump vec4 k;
varying mediump float j;
varying mediump float c;

void main()
{
	gl_Position = dEQP_Position;
	j = vec3(v, 9, u).b;
	k = (t);
	c = 7.0;
	if (s < -3)
		c = r * q;
	else 
		c = float(4) * float(1.75);
	if (p == o)
		k = vec4(7.0, n, m, -4.75) * l;
}
