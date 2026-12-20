precision mediump float;
varying mediump float a;
const bool b = ((bool(false)));
int d = (ivec2(true, 11)).x;
const int e = int(-3 * int(true));

void main()
{
	d = 3;
	int c = e + ivec3(a, d, d).p;
	gl_FragColor = exp(vec4(b, c, b, a).psqt);
}
