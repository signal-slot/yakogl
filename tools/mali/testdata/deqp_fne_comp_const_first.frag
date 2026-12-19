precision mediump float;
varying mediump float a;
varying mediump float b;
void main()
{
	gl_FragColor = vec4(-1.5 != a - b, 0.0, 0.0, 1.0);
}
