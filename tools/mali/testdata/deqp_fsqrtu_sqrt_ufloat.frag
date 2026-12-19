precision mediump float;
uniform mediump float u;
varying mediump float d;

void main()
{
	gl_FragColor = vec4(sqrt(u), d, d, d);
}
