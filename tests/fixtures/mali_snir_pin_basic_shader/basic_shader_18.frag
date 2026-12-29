precision mediump float;
varying mediump float a;

void main()
{
	gl_FragColor = vec4(float(a), int(0.5), float(0), int(1));
}
