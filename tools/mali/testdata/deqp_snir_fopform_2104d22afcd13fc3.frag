precision mediump float;
uniform mediump vec4 a;
varying mediump vec4 b;
uniform mediump vec2 c;
float e = float(-2) + float(2.0);
const bool f = int(3.0) < int(3.0);

void main()
{
	gl_FragColor = vec4(bool(f), float(e), e, bool(0));
	int d = (5);
	if (vec2(4.75, d) == c)
		gl_FragColor = b * a;
}
