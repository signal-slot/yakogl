precision mediump float;
varying mediump float n;
uniform mediump int u;
const int i = 2;
void main()
{
	gl_FragColor = vec4(0.0);
	if (u >= 1)
		if (n > 0.5)
			gl_FragColor = vec4(float(int(n * 8.0) * i * 3), 0.0, 0.0, 1.0);
}
