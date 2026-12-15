precision mediump float;
uniform mediump int c;

void main()
{
	gl_FragColor = exp2(vec4(c, c, c, c));
}
