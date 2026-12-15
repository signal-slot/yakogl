precision mediump float;
uniform mediump int c;

void main()
{
	gl_FragColor = vec4(c, c, c, c);
	gl_FragColor = exp(gl_FragColor);
}
