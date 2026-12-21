attribute vec4 dEQP_Position;
uniform mediump ivec3 a;
uniform mediump int c;
attribute float d;
int e = (int(5.0)) + int(float(false));
const bool f = int(2) * 1 > int(0);
const bool g = (int(6)) != ivec3(6, f, -16).x;
const int h = int(1.0);
uniform mediump ivec4 i;
float j = vec4(float(g), int(h), h, 4).w;
const int k = -1;
const bool l = true;
const bool m = float(-6) + float(5.5) > float(-4) + float(k);
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = vec4((float(d)), f, 0.5, c * h);
	e = e * 1;
	e = h;
	ivec3 b = a.zxy * ivec4(m, m, 1.0, h).qps;
	if (vec4(l, f, k, j).w <= float(-9) * float(-0.5) + 0.001)
		if (int(float(e)) <= (e))
			b = (i.wzx);
		else 
			e = 2 * (h);
	else if (bvec4(false, g, g, f).qs.y)
		v_color = vec4(e - 1, bool(d), bool(bool(c)), b != a);
}
