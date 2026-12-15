precision mediump float;
const int b = int(-5.0) - (-3);
varying mediump float c;
const float d = float(0.75) * -1.0 * (-1.0);
const float e = vec4(b, 2.6, true, d).g - log2(float(64));
const int f = int(float(28)) + -5 * int(1.0);
const bool g = bool(int(-1) + int(true));
varying mediump float h;
const bool j = bool(-1.0 * -1.0);
uniform mediump int k;
varying mediump float l;
varying mediump vec4 m;
const ivec2 n = (ivec2(b, 2.0)) + ivec2(j, b);
varying mediump float o;
varying mediump vec3 p;

void main()
{
	gl_FragColor = vec4(m.b, inversesqrt(l), float(o), p.x);
	gl_FragColor = vec4(vec3(h, -0.625, b).y, float(o) - -7.25, k, n.y);
	gl_FragColor = exp(gl_FragColor.tspq);
	vec4 i = m;
	i = sqrt(exp2(vec4(l, false, k, j)));
	gl_FragColor = log(exp2(gl_FragColor));
	vec4 a = log(exp2(gl_FragColor));
	gl_FragColor = vec4(h, g, f, e) * vec4(d, c, -0.75, -1) * (vec4(0.25, b, 0.25, -1.0));
	gl_FragColor = a;
}
