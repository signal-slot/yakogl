attribute vec4 dEQP_Position;
attribute float v;
attribute float l;
const float j = vec3(-13, -0.5, false).g;
const int i = int(0);
float m = float(-10.25) + 8.25;
const int n = -3;
vec2 o = vec2(n, n) - vec2(n, j);
int q = ivec3(n, -1, true).g;
attribute float p;
attribute float r;
uniform mediump float s;
float t = float(8) * j;
float u = float(float(14.0));
varying mediump vec4 d;
varying mediump float f;

void main()
{
	gl_Position = dEQP_Position;
	f = float(v);
	d = vec4(u, float(t), float(s), int(r));
	{
		o = vec2(q, p).rg;
	}
	if (o != vec2(-2, n))
		f = m;
	{
		float k = 2.5 * l;
		d = vec4(-8.75, k, f, j) * vec4(-0.25, 2.0, i, 2.0);
	}
}
