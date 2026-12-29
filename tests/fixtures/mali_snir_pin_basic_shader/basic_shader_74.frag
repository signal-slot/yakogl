precision mediump float;
uniform mediump vec4 c;
int b = (int(3.0));
int a = -7 + int(-1.75);

void main()
{
	gl_FragColor = c - vec4(-8, b, a, -8.0);
}
