precision mediump float;
vec4 d = vec4(2, 6, 0.5, -5.5) + vec4(-1.0, -6, -0.5, 6);
float a = (float(5.25));
const int b = -15 - -8;
const bool c = bool(float(0.5));

void main()
{
	gl_FragColor = d.abgr;
	if (c)
		gl_FragColor = vec4(b, a, 6, -5) - vec4(-7, 5, 5.5, -5.25);
}
