attribute vec4 dEQP_Position;
int c = -12 - int(-5.0);
uniform mediump int d;
const int e = int(float(true));
const bool f = -4 < e;
const bool g = vec2(0, 3.0) != vec2(f, 4.25);
attribute float h;
const ivec3 i = ivec3(e, f, g) - ivec3(3, g, e);
int j = int(-22) - int(-4);
int k = -7 * 1;

void main()
{
	gl_Position = dEQP_Position;
	if (true)
		c = int(k);
	else 
		c = int(j) - int(c);
	ivec3 b = i + ivec3(g, h, g);
	if (vec2(e, d) != vec2(f, e))
		c = -14 + int(true);
	else 
		c = int(bool(1));
	b = ivec3(d, int(true), int(c));
}
