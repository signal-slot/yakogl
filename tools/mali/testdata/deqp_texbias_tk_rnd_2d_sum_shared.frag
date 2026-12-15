precision mediump float;
uniform sampler2D a;
varying mediump float b;
const int c = int(true) - int(-8.75) + (int(9.75));
varying mediump vec2 d;
vec4 e = (vec4(true, 9.25, false, 2.5) - vec4(0.0, c, -10, -3.0));
const int f = int((1));
int g = int(-17.0) + 2 - int(-5.0);
varying mediump float h;
const bool i = ((bool(true)));

void main()
{
	e = ((vec4(i, h, g, f)));
	gl_FragColor = texture2D(a, (d), float(c) + b);
}
