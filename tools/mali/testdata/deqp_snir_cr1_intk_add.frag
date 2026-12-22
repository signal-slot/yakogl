precision mediump float;
varying mediump float n;
uniform mediump int u;
const int i = -5;
void main()
{
	gl_FragColor = vec4(1.0);
	if (n < 0.25)
		gl_FragColor = vec4(0.5);
	else if (u != 3)
		gl_FragColor = vec4(float(int(n * 4.0) + i + 7) * 0.125, 0.0, n, 1.0);
}
