precision mediump float;
const bool b = bool(true);
const float c = float(int(1));
const int d = int(-1.0) * int(b);
uniform mediump int e;
varying mediump float f;
const int g = (1);
varying mediump vec4 h;
varying mediump vec4 i;
ivec4 j = ivec4(d, 7, -5.25, -6) - ivec4(-6, c, -6.0, -5.0);
ivec4 k = ivec4(c, g, 4.25, d).gbra;
const float l = vec2(c, b).t;
const bool m = false;

void main()
{
	bvec4 a = (bvec4(g, m, 0.0, l));
	if (k == j)
		gl_FragColor = i;
	gl_FragColor = h * vec4(g, f, e, d);
	if (c <= float(b) + 0.001)
		a = (a);
}
