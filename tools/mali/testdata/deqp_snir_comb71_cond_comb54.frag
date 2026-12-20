precision mediump float;
const float e = float(vec2(5.5, 6.75).x);
const float d = float((-4.75));
varying mediump vec4 c;
varying mediump float a;
const int b = int(-2) * int(true) + 2;

void main()
{
	gl_FragColor = vec4(e, 4, 4.25, d).rgba - c.qspt;
	gl_FragColor = gl_FragColor.wyzx * vec4(b, 0, int(a), 1);
}
