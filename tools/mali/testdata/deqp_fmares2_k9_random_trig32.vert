attribute vec4 dEQP_Position;
const bvec2 a = (bvec2(float(false), float(1.0)));
const bool b = bool(bool(true));
const ivec3 c = ((ivec3(-2.0, b, true)));
attribute float d;
attribute float e;
float f = sin(vec2(-0.25, -0.625)).y;
ivec2 h = ivec4(9.25, -3, b, 7).zw - ivec2(b, 5.5).st;
const ivec2 i = ((ivec2(b, true)));
ivec2 j = i * i;
int k = int(13) * int(1.0) * ivec4(b, 1, 6.0, true).g;
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = vec4(5.75, -20, k, -11.5) + vec4(3.5, 8, -0.25, 8.0) - (vec4(-13, -5, -2, 4.0));
	vec4 g = (vec4(false, k, -9.625, int(9.0)));
	h = i;
	v_color = vec4(-20, -33.625, 13.5, k).sqtp + (v_color);
	h = (j) * i.ts;
	v_color = (g) * asin(vec4(0.375, f, e, 0));
	v_color = v_color;
	v_color = vec4(asin(float(d)), c.t, b, a.r);
}
