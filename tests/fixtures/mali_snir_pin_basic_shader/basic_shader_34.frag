precision mediump float;
int d = 1;
uniform mediump int c;
varying mediump float b;
float a = float(5) - 4.0;

void main()
{
	gl_FragColor = vec4(0, d, bool(c), bool(b));
	if (int(a) >= 1)
		false;
}
