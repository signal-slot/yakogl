precision mediump float;
const int c = 3 + int(3) - 6;
const float b = cos(float(0.0)) - tan(float(c));
uniform mediump float a;

void main()
{
	gl_FragColor = atan(vec4(bool(c), a, b, a));
}
