precision mediump float;
varying mediump vec4 b;
varying mediump float a;

void main()
{
	gl_FragColor = exp2(b + vec4(8, -5.5, a, -1.0));
}
