precision mediump float;
varying mediump float b;
varying mediump float c;
uniform mediump int a;

void main()
{
	bool r = vec2(c, b) == vec2(float(a), 0.5);
	gl_FragColor = vec4(r, r, r, 1.0);
}
