precision mediump float;
uniform mediump int b;
varying mediump float c;
const bool d = (bvec2(1, 1)).t;
const float e = vec4(true, -3.0, false, 4.25).w + (-4.5);
const bool f = d;
const float g = -0.75;
const vec4 i = vec4(vec2(6, -11).x, float(e), vec2(-0.5, f).s, vec2(5.5, 2.5).g);
const float j = float(-0.5) * float(-1.0) * 2.0;
varying mediump float k;
varying mediump vec4 l;
uniform sampler2D m;
varying mediump vec2 n;
vec4 o = vec4((4), int(16) * int(13), bool(int(f)), ivec4(j, -2, 7, 16).w);

void main()
{
	gl_FragColor = (vec4(7.5, d, c, true)).pstq;
	o = gl_FragColor;
	vec4 h = texture2D(m, vec2(j, b) - n);
	gl_FragColor = gl_FragColor;
	h = l - vec4(k, 2.0, c, j) + i;
	gl_FragColor = h;
	gl_FragColor = gl_FragColor * vec4(g, 1.5, -0.25, f) * (vec4(e, 0.25, 0, d));
	int a = int(c) * int(true) + b * 1;
	a = a;
}
