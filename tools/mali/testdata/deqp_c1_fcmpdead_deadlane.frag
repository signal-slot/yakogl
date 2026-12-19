precision mediump float;
varying mediump float b;
varying mediump float c;
uniform mediump int a;
void main()
{
	gl_FragColor = vec4(b);
	if (vec2(c, 7) == vec2(float(a), 5.625))
		gl_FragColor = vec4(0.0);
	if (int(c) == 1)
		gl_FragColor = vec4(c);
}
