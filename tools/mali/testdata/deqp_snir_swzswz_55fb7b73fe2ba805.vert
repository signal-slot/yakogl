attribute vec4 dEQP_Position;
attribute float a;
attribute float b;
const bool c = bool(1 * 1);
ivec4 d = (ivec4(-7.5, -16, -3.0, -7.0) - ivec4(-1, -11, 5.0, false));
uniform mediump int g;
const bool h = bool(float(-4.0) + float(5));
attribute float i;
const vec3 j = vec3(9, -5.125, 0.625) * vec3(0.75, 2.0, 1.25) - vec4(3.0, true, 3.5, -10).zwx;
uniform mediump int k;
uniform mediump int l;
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = vec4(c, 0, true, 0).agrb.pqst;
	ivec4 e = ivec4(g, float(g), b, int(-4.0)).xzyw;
	if (vec2(k, -3.75) != (vec2(9, -3.75)))
	{
		e = ivec4(i, g, -9.0, -4.0).pstq * (ivec4(1.0, 1.0, a, a));
		d = d;
		e = ivec4(int(-10.75), b, float(g), float(-4)) * ivec4(1, c, 1, 1).argb;
		e = (ivec4(g, c, b, -11.25) - ivec4(2, 5.0, 2, -7));
	}
	else 
		e = e * ivec4(1, h, a, 1).xwyz;
	int f = int(l) - g + k;
	if (j.tps == vec3(int(a), i, 3.75))
		if ((int(h)) <= ivec2(a, c).g)
			d = ivec4((float(g)), b, float(b), (int(f)));
		else 
			e - d;
	else if ((bvec2(0.25, c)).r)
		(vec4(b, a, a, -1)).b + 0.001 >= float(float(2.875) * float(0.75));
}
