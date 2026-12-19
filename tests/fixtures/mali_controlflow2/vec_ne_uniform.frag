precision mediump float;
varying mediump vec4 o;
const int a = int(-7);
varying mediump float b;
const bool c = (false);
const float d = 1.5;
varying mediump vec4 f;
uniform mediump int g;
uniform mediump int h;
uniform mediump float i;
const bool j = bool(true);
const bool k = vec3(-1.0, -0.5, 1.0) != vec3(-1, -0.5, 1.0);
varying mediump vec4 l;
const float m = float(-3.5) - float(-4);
int n = 11 - 8;

void main()
{
	gl_FragColor = o.tsqp;
	if (gl_FragColor != vec4(n, h, m, k))
		gl_FragColor = l + vec4(0, -4, d, j);
	vec4 e = vec4(k, j, b, c).zxwy;
	if (i < d)
		e = vec4(b, h, c, g) * f;
	gl_FragColor = vec4(d, 1, 7.0, 7.5) + vec4(-1, c, b, a);
}
