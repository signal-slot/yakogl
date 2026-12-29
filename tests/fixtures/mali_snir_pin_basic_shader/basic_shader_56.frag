precision mediump float;
vec4 a = vec4(0.0, false, 0.0, 0).rbga;
vec4 b = vec4(-12, 11.25, 0.5, 1.5) + vec4(4.5, -4, 6.0, 6.5);
varying mediump float c;
varying mediump float d;
const int e = -6 - int(1.0);
const bool f = bvec4(0.75, false, false, true).x;
float g = 0.5 * float(false);

void main()
{
	gl_FragColor = a;
	if (bvec2(g, f).y)
		a = vec4(e, 7.5, d, c) - b;
}
