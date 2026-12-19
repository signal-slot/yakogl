precision mediump float;
varying mediump vec4 a;
uniform mediump vec4 b;

void main()
{
	gl_FragColor = cos(a + b);
}
