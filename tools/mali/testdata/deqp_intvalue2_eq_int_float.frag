precision mediump float;
varying mediump float c;
uniform mediump int a;

void main()
{
	bool r = c == float(a);
	gl_FragColor = vec4(r, r, r, 1.0);
}
