precision mediump float;
varying mediump vec4 c;
const float b = 13.5 - float(6.0);
const bool a = bool(bool(false));

void main()
{
	gl_FragColor = c - vec4(-2, b, -2, a);
}
