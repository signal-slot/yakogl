precision mediump float;
uniform samplerCube a;
varying mediump vec3 b;
const float z = (7.0) - log2(16.0);
const int y = ivec2(sqrt(vec2(z, 4).r), float(float(-1.5) - float(-2.5))).g;
const int w = (ivec3(z, 14, -21) + ivec3(z, z, -5)).zxy.s;
const int v = (ivec4(z, 1, true, w).tsp * (ivec3(1.0, y, y))).r;
const float u = vec3(int(sqrt(float(z))), vec2(-0.25, z).r * log2(float(2)), (int(3) < 4)).g;
uniform mediump float t;
const float s = -17.8 * (exp(float(-5.0) + 5.0));
varying mediump float r;
const float q = (-1.0);
uniform mediump vec4 p;
float o = float((ivec2(2.5, 6.75) * ivec2(u, 1)).g);
const int n = ((ivec2(10, true))).rg.x;
const bool m = exp(float(ivec4(n, v, u, 0.0).a)) + 0.001 >= inversesqrt(float(8.625) - 2.0 + (-6.5));
const bool l = bool(int(sqrt(exp2(float(m)))));
const int k = (ivec4(true, u, -22, l) * ivec4(z, l, 1.0, q)).xzy.t;
const int h = ivec3(l, -6.0, l).ts.x - ((-4)) * (ivec2(l, n)).s;
const int g = ivec2(-7.0, tan(tan(float(u)))).x;
varying mediump float f;
varying mediump float e;
varying mediump vec4 d;
varying mediump vec4 c;
uniform mediump int aa;
const bool ab = vec4(z, 12, 4, -8.5).abg + vec3(3.5, -7.5, -6) + vec3(float(int(6)), vec4(4.0, m, s, u).s, 1.0 + float(g)) == sqrt(vec4(y, 0.25, 1, m).zwyx).spt;
const ivec4 ac = ivec4(int(true), true, z, int(q)) - ivec4(l, 5.0, 10.0, g).brga + (ivec4(h, true, -2.0, q)).qspt - (ivec4(v, 4.75, g, g).xwyz + ivec4(z, v, -1, u) * ivec4(ab, ab, true, y));
vec4 ad = vec4((ivec3(v, true, 5)).z, log(float(n)) <= vec4(m, m, g, v).w + 0.001, ivec4(u, g, true, true).pst.p, 0.5 * float(-1.0) * 1.0).xzyw;

void main()
{
	gl_FragColor = ad;
	int x = 2 + ac.p;
	if (((ab)))
		o = (vec2(aa, l).xy.r);
	else 
	{
		int j = w;
		vec4 i = vec4(float(int(z) * 1 * int(y)), -7 - int((float(x))), float(w * v) * u, t);
		i = vec4(s + r, (r), 3.7, 20.1 * q) + (p + i) + vec4(tan(1.25), (-1), vec2(o, j).x, exp(float(l))).spqt;
		i = vec4(n - int(6), (vec4(e, m, -7, l).rgab.q), int(k - j * 1), -0.5);
		gl_FragColor = (vec4(h, g, f, e).zywx - (d)) * ((c));
	}
	gl_FragColor = textureCube(a, b + gl_FragColor.bagr.zwy);
	{
	}
}
