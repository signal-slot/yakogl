precision mediump float;
varying mediump float b;
varying mediump float e;
varying mediump float g;
void main()
{
	gl_FragColor = vec4(inversesqrt(4.0) * b, 2.0 * (e * 3.0), 1.0, 0.5);
}
