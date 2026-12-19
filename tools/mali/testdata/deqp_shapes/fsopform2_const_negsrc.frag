precision mediump float;
const float a = 7.5;
const vec4 b = vec4(-2.5, (-7.0), 8.5 - float(3.0), -4.0 * float(-1.25));
varying mediump vec4 c;
uniform mediump vec4 d;
const float f = float(float(-2.25) + 0.75);
const float g = (float(-3.0)) - 4.0;
const float h = (float(3.0) + float(1.5));
const float i = (11.0 + float(-3.0));
varying mediump vec4 j;
const float k = (2.25 - float(2.5));
const float l = 11.0 * (float(-0.25));

void main()
{
	gl_FragColor = (vec4(float(8.0), h, -7.0, float(0.5)));
	float m = float(4.5) + float(-0.0) + float(-4.5);
	vec4 e = (vec4(f, h, i, f)) - d;
	m = m;
	e = vec4(l, 14.5, l, -13.5) * vec4(-0.5, m, l, k) - j;
	e = vec4(i, h, (g), float(-1.0) - f);
	gl_FragColor = d + gl_FragColor;
	gl_FragColor = c * gl_FragColor;
	gl_FragColor = b + vec4(5.0, a, -6.0, -1.5) - gl_FragColor;
}
