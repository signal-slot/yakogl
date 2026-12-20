precision mediump float;
varying mediump vec4 e;
const float d = log(float(192.375) + float(14));
const float a = float(int(-2.0)) - (float(-1.25));
const bool b = bool(int(8.0) + int(-7.0));
uniform mediump int c;

void main()
{
	gl_FragColor = e.arbg - vec4(8.0, d, float(d), false);
	true;
	gl_FragColor = exp2(gl_FragColor * vec4(c, b, a, -0.25));
	gl_FragColor = sqrt(gl_FragColor);
}
