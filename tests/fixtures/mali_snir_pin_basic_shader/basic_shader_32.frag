precision mediump float;
const float f = -4.0 * 0.5;
const int e = (int(10.0));
const float d = 0.5;
const float a = -4.5;
varying mediump float b;
const int c = int(false) * 1;

void main()
{
	gl_FragColor = vec4(-2, f, -3.5, e) * vec4(1.5, -0.25, 1.0, d);
	gl_FragColor = gl_FragColor + vec4(b, c, b, a);
}
