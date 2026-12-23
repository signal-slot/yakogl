precision mediump float;
const float a = float(0.375) * float(2.0) * 1.0;
varying mediump vec4 b;
const vec4 d = (vec4(9.0, -1.0, 0.25, -6.25)) - vec4(-8, -0.75, 0, 4) * vec4(-1.0, 2, 0.5, -1.5);
const vec4 e = vec4(3 + -4, float(1.0), (0.5), float(-1.75));
const vec4 f = vec4(int(2) - 1, 1.75, 1.0 * -0.5, -3.25 + 1.5);
const vec4 g = (vec4(6.5, -2.0, 115, 6.0) * vec4(-0.25, 1, -1, 0.5));
varying mediump float h;
const float j = 5.25;

void main()
{
	gl_FragColor = vec4(int(-10.0) - int(-11), (h), float(-2) + 0.2, (int(6)));
	gl_FragColor = vec4(int(-5), 5, float(j), int(2.25)) + gl_FragColor;
	gl_FragColor = gl_FragColor;
	gl_FragColor = vec4(-3.5, float(-5.5) - -6.0, -5 * 1, float(3.0));
	gl_FragColor = ((gl_FragColor));
	float i = (float(2.0)) * 1.75;
	gl_FragColor = vec4(1.625, -0.25, j, -3) - gl_FragColor - vec4(i, int(1), int(i), h);
	vec4 c = g * (f);
	c = c * e * d;
	gl_FragColor = b - gl_FragColor * vec4(-1.75, 2, a, 0.5);
}
