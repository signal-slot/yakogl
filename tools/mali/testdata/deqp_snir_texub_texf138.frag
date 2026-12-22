precision mediump float;
float n = float(float(16.625)) * float(2);
const float m = -4.8;
float l = vec4(m, m, true, 12.75).q * -0.5;
const float k = (vec2(-8.7, 6)).r;
const vec4 j = vec4(-3.0, 5.0, -6.75, -3.75).zxwy - vec4(4.0, -5.5, -6.5, -4.0).pqts;
uniform sampler2D a;
varying mediump vec2 b;
const bool c = bvec2(true, 1).xy.g;
const int d = int((bool(c)));
vec4 e = vec4(c, float(9) + -7.25, k, int(int(-2)));
varying mediump float f;
const float h = 3.5;
uniform mediump int i;

void main()
{
	gl_FragColor = (vec4(n, m, l, k) * j);
	int g = int(b.x);
	gl_FragColor = gl_FragColor - vec4(i, h, g, f) - (e);
	gl_FragColor = texture2D(a, vec2(d, c) * b);
}
