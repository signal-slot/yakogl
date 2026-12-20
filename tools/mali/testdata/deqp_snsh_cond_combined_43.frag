precision mediump float;
uniform mediump vec4 a;
const bool b = bvec4(0, 1, 0, 0.5).rgab.r;
const bool c = (bvec4(1, b, 0.25, b)).g;
const int d = ivec3(b, -16, 5.75).x * 1;
varying mediump float e;
const bvec4 f = bvec4((false), int(c), d, float(3) + float(-2));
varying mediump float g;
uniform mediump int h;
varying mediump float i;
uniform mediump int j;
varying mediump vec3 k;
varying mediump vec3 l;
varying mediump float m;
const vec4 n = vec4((float(4.5)), (float(-2.5)), float(float(2.5)), (int(2.0)));
const int o = 8;

void main()
{
	gl_FragColor = vec4(m, -9.0, g, o) - n - vec4(-3.5, int(-7.0), float(-4), float(e));
	if (float(int(d)) <= m + 0.001)
		gl_FragColor = gl_FragColor;
	else if (l == (k))
		(float(2.75) - float(j)) <= float(float(-0.25) - i) + 0.001;
	if (h - h > int(g) - 0)
		gl_FragColor = gl_FragColor;
	if (f.z)
		if (bool(float(e) + -4.5))
			gl_FragColor = (vec4(1.75, d, c, b)) * a;
}
