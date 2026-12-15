precision mediump float;
varying mediump float b;
varying mediump float a;

void main()
{
	gl_FragColor = (vec4(b, float(a), a, a));
}
