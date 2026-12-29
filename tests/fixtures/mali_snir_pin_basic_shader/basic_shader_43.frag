precision mediump float;
vec4 e = (vec4(1, true, 0.5, 0.5));
varying mediump float a;
const int b = (int(-1.75));
varying mediump float c;
const int d = int(4) + -4;

void main()
{
	gl_FragColor = e;
	if (a != float(1.0))
		gl_FragColor = vec4(d, c, -0.25, 0.5) * vec4(1, b, a, true);
}
