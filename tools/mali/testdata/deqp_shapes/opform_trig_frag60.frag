precision mediump float;
varying mediump float e;
varying mediump float d;
const float c = float(-3) - float(-4.0) - float(float(-7.0));
const int a = (int(2.0) + 2);
const vec4 b = ((vec4(3.5, 13, -8.0, 11.0)));

void main()
{
	gl_FragColor = (vec4(e, 6.5, d, c)).sqpt;
	gl_FragColor = b - gl_FragColor - (vec4(0.5, a, -3.75, 4));
}
