precision mediump float;
varying mediump float c;
uniform mediump int a;

void main()
{
	mediump float r = (c == float(a)) ? 1.0 : 0.0;
	gl_FragColor = vec4(r, r, r, 1.0);
}
