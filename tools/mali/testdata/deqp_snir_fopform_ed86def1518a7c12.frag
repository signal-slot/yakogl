precision mediump float;
uniform mediump float a;
const float b = -0.25;
const float c = (vec3(b, b, 0.25)).z;
const float d = vec3(false, c, 2.5).z * (-0.5);
const float e = -0.5;
const float f = 6.75 + float(-6.5) + vec4(12, 5, true, -2).a;
varying mediump float g;
uniform mediump float h;
const int i = int(vec2(-8.0, c).s);
const vec4 j = ((vec4(4, -2.5, 9.625, 7.625)));
uniform mediump float k;
const bool m = bool((bool(1)));
varying mediump float n;
const bool o = m;
const int p = int(3.5 + float(-2.5));
const bool q = (bvec4(1, c, 1, o)).b;
const bvec4 r = bvec4(ivec2(q, o).g, bvec4(c, c, c, p).x, p, float(6.0) - float(5.0));
varying mediump float s;

void main()
{
	gl_FragColor = (vec4(float(i), float(4), float(-10.7), -2.5));
	gl_FragColor = gl_FragColor - gl_FragColor;
	gl_FragColor = (vec4(n, int(s), false, s));
	bvec4 l = r.stqp;
	gl_FragColor = vec4(int(q) * p, o, ivec2(o, n).r, m);
	l = l;
	gl_FragColor = vec4(int(true) + int(k), true, (e), bool(int(c)));
	gl_FragColor = j;
	gl_FragColor = gl_FragColor * vec4(0.5, -1.5, -1, -1.0) + vec4(i, h, -2.5, g) * vec4(-0.25, 1.5, d, f);
	gl_FragColor = gl_FragColor * vec4(e, b, d, -0.75) * (vec4(c, 0.5, b, a));
	gl_FragColor = gl_FragColor * vec4(-0.25, -0.5, b, a).qtps;
}
