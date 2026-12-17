precision mediump float;
uniform mediump int l;
varying mediump float j;

void main()
{
	gl_FragColor = vec4(j == float(l) ? 1.0 : 0.0);
}
