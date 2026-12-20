precision mediump float;
const float a = (-4.5 + 4.5);
const int b = 4 + -5;
varying mediump float c;
ivec4 d = (ivec4(true, a, a, a)) * ivec4(b, b, bool(1), float(true));
const bool e = (float(-1.5)) <= a + 0.001;
uniform mediump float f;
float g = -0.5;
varying mediump float h;
const float i = -1.75 * float(-2.0) + float(10.0) * float(-0.75);
float j = (float(5) + float(-6.25));
ivec3 k = ivec3(-6.0, -6.0, 3.0) * ivec3(1, 1, true) + ivec3(float(7.0), float(7), int(-2.0));
varying mediump float l;
bvec2 m = (bvec2(0, float(e)));
varying mediump float n;
int o = (int(false)) * int(true);

void main()
{
	m = (bvec2(o, n));
	k = (ivec3(g, l, c) * k);
	d = (ivec4(j, float(i), int(h), bool(e)));
	gl_FragColor = vec4(g - a, bool(bool(0)), (-0.5), ivec4(g, -4.0, f, e) == d);
	gl_FragColor = (gl_FragColor * vec4(c, b, b, a));
}
