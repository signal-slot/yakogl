precision mediump float;
vec4 a = vec4(float(false), 0, int(1.0), bool(0.25));

void main()
{
	gl_FragColor = a;
}
