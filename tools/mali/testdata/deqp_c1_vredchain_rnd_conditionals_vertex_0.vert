attribute vec4 dEQP_Position;
const int a = ivec4(true, 6, -1.0, 5.0).ywzx.b;
attribute vec4 b;
attribute float c;
const bool d = (-1 != int(a));
const int e = ((1));
uniform mediump float f;
const bool g = vec2(0.5, 3.0) * vec2(2, 1.5) == vec4(-8.0, e, 4, true).qp;
attribute float h;
const float i = -4.25 * 2.0 - vec2(a, -5.5).t;
const bool j = float(6.0) - float(6) > float(0);
attribute vec2 k;
uniform mediump vec2 l;
const bool m = (int(2)) != int(7.0) * e;
uniform mediump float n;
const float o = vec4(i, 0.75, false, i).t + (float(-5.0));
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = (vec4(0.5, -0.5, -3, f)) * vec4(j, -0.0, d, d).sptq;
	if (vec3(o, -6, o) - vec3(n, -4.5, -3) != vec3(e, m, -1).tsp)
		v_color = vec4(float(float(0)), true, l == k, g);
	if (j)
		if (int(i) - int(-7) >= int(4.0))
			v_color = vec4((h), float(g) + 0.001 >= f, vec3(e, d, c).z, 1);
		else 
			v_color = b * vec4(a, int(-2), true, 0);
}
