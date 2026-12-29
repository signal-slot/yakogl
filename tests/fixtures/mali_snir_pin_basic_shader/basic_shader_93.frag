precision mediump float;
const int d = int(12.0) - 5;
const float c = -11.0 * float(0.5);
const int b = (4);
varying mediump vec4 a;

void main()
{
	gl_FragColor = vec4(d, c, -5, b) + a;
}
