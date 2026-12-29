precision mediump float;
const vec4 o = vec4(4.5, 6.5, -3.5, -9).tqsp;
const int n = (int(-5));
const bool m = float(n) <= float(-1.25) + 0.001;
const float l = float(float(7.5));
const int a = -8 - int(-7);
vec4 b = vec4(a, float(n), float(7.25), l);
const bool c = vec3(0.0, 0, true) == vec3(false, false, 1.0);
varying mediump float d;
const int e = -4 * 1;
uniform mediump int f;
ivec3 g = ivec3(0, 1.0, -8.0) + ivec3(3.25, m, 4);
uniform mediump int h;
vec4 i = vec4(7.5, -5.5, 14.5, 1.0) - vec4(6, -4.5, 8.0, -3.0);
varying mediump float j;
int k = a;

void main()
{
	gl_FragColor = o + vec4(n, 7.5, m, l);
	if (vec2(k, j) != vec2(false, j))
		i = i;
	else 
		b = vec4(7, false, false, d) + vec4(c, c, 0.25, h);
	if (g == ivec3(f, f, e))
		b = (vec4(d, true, c, true));
	gl_FragColor = vec4(a, 1.5, -5.5, -4) + gl_FragColor;
}
