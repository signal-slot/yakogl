attribute vec4 dEQP_Position;
uniform mediump float i;
attribute float c;
attribute float d;
const bool e = int(-4.0) * 1 <= (int(-3.0));
attribute vec4 f;
const int g = -4 * 1;
const ivec3 h = ivec4(5.5, -9.75, e, -3.75).rgb + ivec3(true, float(g), int(8.5));
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = vec4(bool(false), bool(e), i * float(c), true);
	int b = (h).z;
	float a = v_color.ptsq.x;
	b = g * 1 + (5);
	if ((bool(float(b))))
		if ((vec4(e, b, 1.75, d)) != (f))
			b = ivec4(e, d, float(c), bool(1.0)).b;
		else 
			v_color = (vec4(false, 0, b, a)).xzyw;
}
