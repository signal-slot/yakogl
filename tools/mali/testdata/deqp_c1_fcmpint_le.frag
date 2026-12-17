precision mediump float;
uniform mediump int l;
varying mediump float j;

void main()
{
	gl_FragColor = vec4(float(l) <= j ? 1.0 : 0.0);
}
