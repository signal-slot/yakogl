precision mediump float;
varying mediump float h;
const float g = vec2(int(-2.25), int(-15)).g;
float f = vec4(g, 6, g, 5.5).a + (-6.0);
const int e = -7;
const int d = 7;
varying mediump float a;
const int b = int((float(8.0)));
const float c = (8.0 * float(0.25));

void main()
{
	gl_FragColor = (vec4(h, g, f, 1.0) + vec4(e, d, 1.0, true));
	gl_FragColor = (vec4(c, b, -0.5, a)) + gl_FragColor;
}
