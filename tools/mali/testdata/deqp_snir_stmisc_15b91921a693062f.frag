precision mediump float;
varying mediump float s;
const bool r = (bvec4(1.0, true, false, true)).s;
const bool b = (bvec2(0, 1)).x;
varying mediump float c;
varying mediump float d;
const bool e = (r);
vec4 f = vec4(float(3.5), int(-9), int(5), b).zyxw;
const float g = float(int(1)) * float(r);
const int i = int(6) - 2 + -1;
uniform mediump int j;
const float k = vec2(9.25, i).s + 5.5 * float(-1.0);
vec4 l = (vec4(2, float(10), float(8), int(-2.75)));
varying mediump vec4 m;
varying mediump float n;
const int o = (ivec3(-3.0, r, i).s);
const int p = int(float(8.0)) * ivec4(r, r, r, k).t;
const float q = float(float(-13.75) - -7.5);

void main()
{
	gl_FragColor = vec4(6.0, float(10.0), -14.25, float(s)) * vec4(0.5, -1, -0.5, r).tpsq;
	gl_FragColor = vec4(-5.0, q, -9.25, q) - (gl_FragColor);
	int h = p + o + int(int(-3));
	gl_FragColor = (vec4(5, d, 5, n) * gl_FragColor);
	gl_FragColor = m + l - gl_FragColor;
	gl_FragColor = vec4(k, j, 1, i) * vec4(-1.75, h, g, 1) - f;
	gl_FragColor = gl_FragColor.abgr;
	int a = -11 - ivec3(e, -9, e).t;
	gl_FragColor = sqrt(exp2(vec4(d, c, b, a)));
}
