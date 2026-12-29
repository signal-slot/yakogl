precision mediump float;
const int b = 2 * int(1) + int(-3.0) * int(true);
const int c = (-4 + int(6.0));
varying mediump float d;
uniform mediump float e;
const vec4 f = vec4(5.5, 4.75, -8, -2.0) * vec4(-1.0, true, -1.0, -1) - (vec4(-5, 3.5, 7.0, 1.5));
const int g = 1;
const float h = float(2) * float(b) * (-0.5);
const float i = float(5.0) + (-6.5);
const vec4 j = vec4(-0.25, 2.0, -12, -11.5) + vec4(-6.0, 5, i, -3.0) + vec4(float(4.0), int(-1.0), int(8), -2);
const vec4 k = vec4(5.5, 1.0, int(-8), int(-1.0)) - (vec4(-0.5, -2.5, -2.0, 4.5));
const float l = float(-5.0) * (float(b));
const vec4 m = vec4((float(-21.25)), float(float(6.75)), float(17.25) - 7.5, float(-5.75));

void main()
{
	gl_FragColor = vec4(float(2.75) + float(-4.75), float(float(3.5)), 8.0 - float(-4), float(-14.5) + 6.75);
	gl_FragColor = gl_FragColor * vec4(float(1.75), h, float(-0.5), -1);
	gl_FragColor = vec4(-11.5, -0.5, -6.0, 7.5) + vec4(c, 3.0, 5.5, 6) - (gl_FragColor);
	gl_FragColor = vec4(8.1, -18.1, -12.2, -18.95) + gl_FragColor + vec4(3, 9.875, d, 21) * vec4(g, 0.75, -1, 0.75);
	gl_FragColor = vec4(float(float(7.5)), (l), -8 + 7, float(6.0) * float(d));
	gl_FragColor = m - vec4(-2.5, l, 8, -5) + gl_FragColor;
	gl_FragColor = gl_FragColor + k - j * vec4(i, h, g, 0.5);
	gl_FragColor = gl_FragColor * f - vec4(e, 5.5, d, c);
	vec4 a = (vec4(-0.5, -2, float(-4), float(b)));
	gl_FragColor = a * gl_FragColor;
}
