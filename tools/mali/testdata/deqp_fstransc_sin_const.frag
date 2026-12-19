precision mediump float;
varying mediump vec4 a;

void main()
{
	gl_FragColor = a * sin(vec4(0.5, 1.0, 1.5, 2.0));
}
