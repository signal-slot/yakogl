precision mediump float;
varying mediump vec4 g;
varying mediump vec4 a;
uniform mediump float b;
uniform mediump float c;
uniform mediump int f;

void main()
{
	gl_FragColor = g;
	int e = (f);
	int d = int(float(e));
	gl_FragColor = gl_FragColor + vec4(-5, d, c, b);
	gl_FragColor = a;
}
