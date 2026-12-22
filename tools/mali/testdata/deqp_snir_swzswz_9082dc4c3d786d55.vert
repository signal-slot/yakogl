attribute vec4 dEQP_Position;
attribute vec4 x;
const float w = float(-8);
const float v = float(float(-8)) + float(4) * float(1.5);
const bool o = ivec3(-1, float(-4), bool(1)) != ivec3(-3, 2, 3.25).pst;
float p = float(5.25) * float(-1.25) * -1.0;
const bool q = (bvec2(1, 0.0)).g;
uniform mediump int r;
uniform mediump int s;
const int t = ivec3(-1, o, true).rbg.s;
float u = (vec4(-3.25, false, o, t)).r;
varying mediump float a;
varying mediump float b;
varying mediump float i;

void main()
{
	gl_Position = dEQP_Position;
	a = x.b + -1.5;
	b = w;
	i = vec3(int(v), t, u).s;
	if (r <= (int(p)))
		vec3(float(-2) * -1.25, (int(u)), t) != vec3(int(float(p)), float(int(s)), r);
	if (true)
		if ((float(a)) < i * float(q))
			i = float(5.25 - p);
		else 
			a = float(float(a) - float(o));
}
