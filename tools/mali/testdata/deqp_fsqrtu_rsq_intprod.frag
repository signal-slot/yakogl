precision mediump float;
uniform mediump int c;
varying mediump float d;

void main()
{
	gl_FragColor = inversesqrt(vec4(d, c, d, c) * vec4(1.5, 2.5, 0.75, 3.0));
}
