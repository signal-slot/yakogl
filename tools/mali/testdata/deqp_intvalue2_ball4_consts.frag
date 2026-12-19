precision mediump float;
varying mediump float b;
varying mediump float c;
uniform mediump int a;

void main()
{
	bool r = vec4(c, 1.0, c, 7.0) == vec4(b, 1.0, float(a), 7.0);
	gl_FragColor = vec4(r, r, r, 1.0);
}
