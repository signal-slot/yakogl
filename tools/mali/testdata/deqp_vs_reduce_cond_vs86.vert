attribute vec4 dEQP_Position;
attribute vec4 a;
const bool b = (ivec3(-5, -4, 1.0)) == ivec3(4.75, -7, 5) + ivec3(-7.0, 5, 2);
attribute float d;
uniform mediump int e;
attribute float f;
const int h = -2;
const ivec4 i = (ivec4(2.25, 0.0, -1.5, h) * ivec4(h, true, 3, -3.25));
float j = float(5.25) - float(4.5) + -0.5 * 1.0;
attribute float k;
attribute float l;
const float n = (-2.0 - 3.5);
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = (vec4(0.625, e, -8.0, -6.0)) * vec4(-0.25, h, h, j).ptsq;
	int m = int(-4.0) * 1 * int(true);
	v_color = v_color * vec4(1.25, true, -1.25, true) + vec4(-3, -4, 2.5, -7.5) * vec4(-0.75, -2.0, d, -0.25);
	if (float(bool(1)) <= f - float(5) + 0.001)
		if (f + float(h) <= float(n) * -0.75 + 0.001)
			v_color = vec4(int(5) + int(m), (false), -4 + e, l < l);
		else 
			v_color = vec4((k), j, i.g, int(h) < -1);
	else 
	{
		int g = h;
		g = ((int(d)));
	}
	int c = 0;
	if ((int(f)) < e * 1)
		v_color = vec4(1, d, bool(c), true).zxwy;
	else 
		v_color = (vec4(0.25, 0, b, b)) * a.tpsq;
}
