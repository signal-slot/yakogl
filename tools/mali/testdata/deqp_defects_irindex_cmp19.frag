precision mediump float;
const float a = -6.0 - float(-7.0) + (float(false));
const bool c = (bool(float(0.0)));
varying mediump vec4 d;
const int e = (int(9)) + -8 * 1;
uniform mediump int f;
varying mediump float g;
const bool h = int(e) - int(3) > int(-3.75) * 1;
const int i = -1;
const float j = float(-8.25) + float(7.0) + float(false) * float(1.5);

void main()
{
	gl_FragColor = (vec4(g, 1.0, j, a) * vec4(-2, i, h, g));
	gl_FragColor = gl_FragColor * gl_FragColor;
	int b = (f * e);
	gl_FragColor = d * vec4(-0.0, c, b, int(a));
}
