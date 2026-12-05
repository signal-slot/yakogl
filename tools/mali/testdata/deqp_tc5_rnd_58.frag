precision mediump float;
const float c = float(float(-10)) + float(26) * float(0.25);
const int f = (ivec2(true, 4).r);
const bool g = (true);
const int h = ivec3(f, float(13.5), g).g;
uniform mediump ivec4 k;
varying mediump float l;
const bool m = (bvec2(f, g)).y;
const bool n = g;
varying mediump float o;
const ivec4 p = ivec4(h, c, true, f) + ivec4(c, c, n, c) + ivec4(m, f, true, c).xzyw;
uniform samplerCube q;

void main()
{
	gl_FragColor = textureCube(q, vec3(-1, 0, 6) + vec3(-3, false, l), c - l);
	ivec4 a = ivec4(true, -10, 7.0, 7.0).xzwy.wyzx;
	float i = vec3(h, m, h).rgb.s;
	ivec4 j = p + ivec4(o, true, m, h) - ivec4(float(n), h, m, int(l));
	j = k.pstq.rbag;
	int e = ivec3(i, h, g).rg.r;
	int d = int(float(-8)) * f;
	int b = int(7.25);
	a = a + ivec4(int(e), int(d), float(c), b);
}
