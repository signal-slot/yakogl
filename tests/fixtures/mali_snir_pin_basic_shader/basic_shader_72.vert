attribute vec4 dEQP_Position;
vec4 ab = vec4(-16, -19.6, false, 5.0) - vec4(-5, -8.0, 0, 4.0);
const bool aa = vec2(-1, 1.0) == vec2(-1, 1);
attribute float z;
attribute vec4 y;
const int l = 9 - 8;
const bool n = int(5.75) > int(2.0);
int o = l;
attribute float p;
float q = (float(-5));
vec2 r = vec2(-0.75, 1.5) * vec2(1.5, 1.75);
float s = (-5.5);
attribute float t;
ivec2 x = (ivec2(l, -4));
float w = float(6.5) * 1.25;
int v = ivec3(aa, n, 0).b;
const float u = float(5.5) + float(3.0);
varying mediump float c;
varying mediump vec4 e;
varying mediump vec2 k;
varying mediump vec4 j;

void main()
{
	gl_Position = dEQP_Position;
	c = 0.5;
	e = ab;
	k = vec4(aa, s, z, v).xy;
	j = y;
	{
		v = x.t;
		s = (w);
		k = vec2(v, u) + k;
		o = int(o);
	}
	k = vec2(t, s) - r;
	int m = ivec2(o, q).y;
	if (float(p) < float(p))
		o * int(n) > int(m) * l;
}
