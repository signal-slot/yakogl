precision mediump float;
varying mediump vec4 g;
const float b = 5.5 - float(-1);
const bool c = vec4(2, 1.0, 1.5, 1.75) == vec4(4, 3, 4, b);
const int d = 1 - 1;
varying mediump float e;
uniform mediump vec4 f;

void main()
{
	gl_FragColor = g;
	vec4 a = (f);
	if (e < float(d))
		a = a + vec4(4.5, c, -3.0, b);
}
