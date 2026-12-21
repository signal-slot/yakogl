attribute vec4 dEQP_Position;
const bvec4 l = ((bvec4(0.5, 0, 0.5, 0)));
const int k = (ivec3(-2, true, true)).r;
vec4 j = vec4(2.5, 16, -5, 2.25).qpts * vec4(-2.0, 1.5, float(0.5), -1.0);
const bool i = (bvec3(0.25, 1.0, true)).y;
const float h = float(-1) * vec3(0.5, k, k).r;
attribute float g;
attribute vec3 f;
const float e = -0.375;
const float d = float(6 - int(7.0));
const int b = 1 * 1 * ivec3(true, d, i).r;
attribute float a;
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = vec4(-4.25, a, -14.5, -4.75) + j + (vec4(8.0, 6.5, 4.5, 7.75));
	{
		if ((l).s)
			j = vec4(k, h, float(0.5), 0.5).gbra;
		if (i)
			v_color = vec4(h, (g), f.t, e * -0.75);
		float c = d;
		v_color = (v_color * vec4(c, b, -0.0, a));
	}
}
