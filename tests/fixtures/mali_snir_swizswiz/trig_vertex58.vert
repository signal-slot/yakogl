attribute vec4 dEQP_Position;
const float c = float((int(-4)));
const int f = int(true);
const bool g = (bool(float(1)));
const int h = (int(4.0));
uniform mediump ivec4 k;
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = sin(asin(vec4(0.5, 0, 0.875, 0)));
	ivec4 a = (ivec4(-22, 12.0, 3, -23.25)) + ivec4(9.25, -5.0, h, 16.5) * ivec4(g, 1.0, 1.0, 1);
	float i = (11.0 - c);
	i = i;
	ivec4 j = k - ivec4(float(g), int(g), true, int(c));
	j = k.pstq.spqt;
	int e = ivec3(i, h, g).st.s;
	int d = int(float(-8)) * f;
	int b = int(7.25);
	a = a + ivec4(int(e), int(d), float(c), b);
}
