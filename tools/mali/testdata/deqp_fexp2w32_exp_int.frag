precision mediump float;
uniform mediump int c;
varying mediump float d;

void main()
{
	gl_FragColor = vec4(exp(float(c)));
}
