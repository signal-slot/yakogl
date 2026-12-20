precision mediump float;
varying mediump float a;
varying mediump float b;
const bool c = bool((0.0));
const int d = int(7.0) + int(-6) * 1;
varying mediump float e;
uniform mediump int f;
const bool g = bool(int(float(1.0)));
varying mediump vec4 h;
uniform mediump vec4 i;
const bool j = bool((false));
varying mediump float k;
const float m = (float(0.125)) * float(int(-2));
const float n = (float(5) - 6.0);
const float o = (3.5 + float(-4.75));
varying mediump float p;
const float q = 0.75;
const float s = -3.5 - float(float(-4));

void main()
{
	gl_FragColor = vec4(e, -2.75, 5.5, -3) + vec4(-3.0, -6.0, -1.0, 4) + vec4(1.5, 3.75, -7.0, k) * vec4(1.5, 2.0, 0.5, -0.25);
	float r = (float(11)) - (float(5.25));
	vec4 l = vec4(4, 8, 8.625, 22.5) + vec4(5.5, -2, -6.5, -6.5) - vec4(1.5, s, a, r) * vec4(-1.25, o, 2, -0.75);
	gl_FragColor = gl_FragColor;
	l = l * vec4(0.25, q, 1.75, 0.5) * (vec4(p, o, n, m));
	gl_FragColor = l * gl_FragColor;
	gl_FragColor = vec4(-4, k, -8.4, j) * i + gl_FragColor;
	gl_FragColor = h * vec4(g, bool(1.0), float(0.75), f);
	gl_FragColor = (gl_FragColor) * vec4(e, d, float(2.0), 1);
	gl_FragColor = vec4(c, float(-1.75), float(b), int(false)) * vec4(true, bool(0.0), a, -1);
}
