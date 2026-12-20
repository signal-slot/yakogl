precision mediump float;
varying mediump float a;
varying mediump float b;
uniform mediump float c;
void main()
{
	gl_FragColor = vec4(-1.5 != a - b, c != a * 2.0, 0.25 != a + b, 1.0);
}
