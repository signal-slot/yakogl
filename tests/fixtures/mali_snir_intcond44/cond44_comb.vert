attribute vec4 dEQP_Position;
vec2 s = vec2(vec3(-0.5, -0.5, 1) == vec3(-0.5, -0.5, 1.0), float(-7));
float r = vec2(float(5.5), bool(0.5)).r;
const int q = ivec3(true, -5.25, -4.0).b * int(float(1));
int p = int(float(10) - 6.0);
attribute float o;
vec3 n = vec3(-0.25, 0.5, -0.75).zxy.grb;
uniform mediump vec3 m;
int k = (int(true)) * q;
const ivec3 l = ivec3(float(q) - float(q), int(-4.5) <= int(-4.0), 0.5 * float(true));
varying mediump float j;
varying mediump vec2 h;
varying mediump float f;
varying mediump float b;
varying mediump vec3 c;

void main()
{
	gl_Position = dEQP_Position;
	j = 1.875 * 1.5 * n.y;
	h = vec2(bool(false), -6) - (s);
	f = float(float(q) + float(7.0));
	b = float(ivec4(-4.0, r, r, o) == ivec4(q, p, p, o));
	c = n * m.tps;
	k = (l.z);
}
