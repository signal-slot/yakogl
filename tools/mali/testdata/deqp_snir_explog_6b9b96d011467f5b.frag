precision mediump float;
varying mediump float f;
const int e = ivec4(true, int(-2), bool(1.0), bool(true)).y;
varying mediump float d;
uniform mediump int c;
varying mediump float b;
float a = log(exp2(float(true)));

void main()
{
	gl_FragColor = vec4(f, e, d, float(c)) * vec4(b, 1, 0.25, float(a));
	gl_FragColor = exp2(gl_FragColor);
	gl_FragColor = gl_FragColor;
}
