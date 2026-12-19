precision mediump float;
varying mediump float a;
varying mediump float b;
uniform mediump float c;
void main()
{
	gl_FragColor = vec4(a * b != c, 0.0, 0.0, 1.0);
}
