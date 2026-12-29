precision mediump float;
vec4 c = vec4(-4.5, -4.5, 3.25, 8.5) + vec4(5.5, 5, -2.5, -8.0);
int a = int(6) * int(1);
int b = (int(3.25));

void main()
{
	gl_FragColor = c;
	if (int(b) <= a)
		gl_FragColor = (gl_FragColor);
}
