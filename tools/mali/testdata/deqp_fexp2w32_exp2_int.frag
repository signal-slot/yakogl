precision mediump float;
uniform mediump int c;
varying mediump float d;

void main()
{
	gl_FragColor = vec4(exp2(float(c)), d, d, 1.0);
}
