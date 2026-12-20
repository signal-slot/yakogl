precision mediump float;
uniform mediump float i;
varying mediump float c;
varying mediump float d;
const bool e = int(-4.0) * 1 <= (int(-3.0));
varying mediump vec4 f;
const int g = -4 * 1;
const ivec3 h = ivec4(5.5, -9.75, e, -3.75).rgb + ivec3(true, float(g), int(8.5));

void main()
{
	gl_FragColor = vec4(bool(false), bool(e), i * float(c), true);
	int b = (h).z;
	float a = gl_FragColor.ptsq.x;
	b = g * 1 + (5);
	if ((bool(float(b))))
		if ((vec4(e, b, 1.75, d)) != (f))
			b = ivec4(e, d, float(c), bool(1.0)).b;
		else 
			gl_FragColor = (vec4(false, 0, b, a)).xzyw;
}
