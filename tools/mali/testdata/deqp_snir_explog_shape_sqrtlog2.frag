precision mediump float;
varying mediump vec4 a;

void main()
{
	gl_FragColor = sqrt(log2(a));
}
