precision mediump float;
varying mediump float c;
uniform mediump int a;
void main()
{
	if (c == float(a))
		gl_FragColor = vec4(1.0, 0.0, 0.0, 1.0);
	else
		gl_FragColor = vec4(0.0, 1.0, 0.0, 1.0);
}
