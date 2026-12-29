precision mediump float;
varying mediump float a;
varying mediump float b;
int c = -17 + int(-1.0) - int(-10.5) * int(1);
uniform mediump int d;

void main()
{
	gl_FragColor = vec4(int(d), bool(a), c, float(8)).qtsp;
	gl_FragColor = sin(asin(vec4(a, b, 0, a)));
}
