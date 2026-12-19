precision mediump float;
const int c = 0;
const float b = log2(float(2.0)) - log(float(2));
uniform mediump float a;

void main()
{
	gl_FragColor = sqrt(vec4(bool(c), a, b, a));
}
