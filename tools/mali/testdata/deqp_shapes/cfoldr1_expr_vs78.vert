attribute vec4 dEQP_Position;
attribute float b;
attribute float c;
uniform mediump float d;
uniform mediump float e;
attribute float f;
attribute float g;
attribute float h;
const bool j = (true);
const bool k = (false);
const bool l = (true);
const bool m = (bool(false));
const bool n = j;
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	bvec4 i = (bvec4(bool(j), bool(n), true, l));
	i = ((bvec4(l, false, n, m)));
	i = (bvec4(l, k, k, j));
	v_color = vec4(h - float(b), (e), g - f, (e));
	false;
	vec4 a = vec4(float(d), float(e), d, float(b)) * vec4(b, b, -0.5, float(c));
	v_color = vec4(-0.25, float(0.5), -1.25, float(b)) * a;
}
