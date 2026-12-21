attribute vec4 dEQP_Position;
uniform mediump float a;
attribute float b;
const int c = (int(5) - 5);
const bool d = bvec3(true, bool(c), bool(0)).t;
const bool l = float(-1.0) * float(1.5) <= float(-6.0) + float(6) + 0.001;
int j = int((l));
const bool h = float(int(-2)) != (float(-0.25));
attribute vec4 g;
attribute float f;
attribute float e;
attribute vec4 m;
const int n = int(ivec4(1, -3.0, l, 5) != ivec4(true, -3, 4, 3));
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = (m).wyzx;
	if (float(float(1)) > a - float(-1.5))
	{
		v_color = vec4(-92, a, l, f) * vec4(e, e, e, 1.0) * vec4(-1.0, b, n, 0).tpqs;
		j = c;
		j = ivec2(b, n).r * ivec2(h, 1.0).g;
	}
	else 
		v_color = (v_color - vec4(e, 1, 2.35, a));
	float i = (m).g;
	{
		float k = vec4(l, b, j, 2.5).q + -1.75;
		j = j;
		i = k;
		if (bvec3(j, i, h).stp.b)
			v_color = g;
		else 
			v_color = vec4(false, f, e, d).zxyw.argb;
	}
	v_color = vec4(d, c, 3, a).pstq * (vec4(b, a, -0.25, -1));
}
