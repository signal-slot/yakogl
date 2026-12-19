precision mediump float;
uniform mediump vec4 u;

void main()
{
	gl_FragColor = inversesqrt(u);
}
