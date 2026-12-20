precision mediump float;
const vec4 f = (vec4(-3.0, 2.5, 4.25, -7.25) + vec4(2.0, -1.5, -3, 7.5));
const float e = float(ivec2(true, -30.0).y);
const int d = ivec4(true, int(4.0), int(e), bool(true)).g;
const vec4 c = (vec4(-0.25, -1.5, 1.25, -2)).qspt;
varying mediump float a;
varying mediump vec4 b;

void main()
{
	gl_FragColor = vec4(1.5, 9, -8, -54.0) * f - vec4(0.5, e, -4, d) * c;
	gl_FragColor = b - vec4(4.5, -7.5, a, 4) + gl_FragColor.gabr;
}
