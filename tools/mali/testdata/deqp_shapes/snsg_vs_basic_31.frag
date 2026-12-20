precision mediump float;
int a = -2 - int(3);
uniform mediump float b;
const float d = (float(4.0));

void main()
{
	int c = (a);
	c = -2;
	gl_FragColor = vec4(d, 5.0, c, 3.5) + vec4(b, a, 3, -3.5);
}
