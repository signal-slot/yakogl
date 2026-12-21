attribute vec4 dEQP_Position;
const int a = -3 * int(bool(true));
attribute float b;
const float c = (vec4(0.25, -7.25, 5.5, 6.75).z);
const int e = int(int(12)) - ivec3(true, 7, a).y;
const vec4 f = (vec4(-2.0, 10.5, -12, e)) - vec4(float(-0.5), 6.5, int(-6.0), int(8.0));
vec4 g = (vec4(-2.5, -11.5, 12.5, 12.0) - vec4(-6.0, -1.5, 4.5, -2.0));
uniform mediump float h;
const bool i = ivec3(0, -1, 0.0) * ivec3(1, 1.0, true) == ivec4(a, -1, 0.0, 0.0).qtp;
const bool j = i;
attribute float k;
bvec3 l = bvec3(ivec2(1, c).r, ivec4(true, e, 1, true).z, bool(i));
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = (vec4(3, -10.75, 1, -23.75)) * vec4(-1.25, -1, 0.25, k).yzxw;
	l = ((l));
	float d = k;
	d = float(ivec3(b, 3, j).t);
	if ((i))
		g = (vec4(h, float(-10), 8.0, 14));
	else 
		v_color = g + f - vec4(-3, 4.5, e, d).grab;
	v_color = v_color - vec4(c, b, -3.5, a).abgr;
}
