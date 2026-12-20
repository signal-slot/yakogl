precision mediump float;
varying mediump float b;
varying mediump float c;

void main()
{
	vec4 a = vec4(int(c), bool(0), int(b), int(0)).wzyx;
	gl_FragColor = exp(a);
}
