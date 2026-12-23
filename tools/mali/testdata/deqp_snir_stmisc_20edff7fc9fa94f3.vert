attribute vec4 dEQP_Position;
attribute vec4 r;
const float s = (vec3(-2, 8.0, true)).p;
const float t = vec3(s, -0.5, false).g * float(-1.0);
vec4 u = vec4(-6, true, t, 11.5) - vec4(t, t, false, 2.0) - (vec4(t, t, -15, 8));
uniform mediump float v;
varying mediump float p;
varying mediump vec4 b;
varying mediump vec2 h;
varying mediump vec2 k;
varying mediump vec4 j;

void main()
{
	gl_Position = dEQP_Position;
	p = (float(0.25));
	b = vec4(-3.25, -5.25, 4, 11.75) + vec4(8.0, -1.5, -7.0, -3.0) - vec4(float(5.25), -5, float(-3.5), float(8));
	h = vec2(0, -1.75) * vec2(1.25, -0.5) * vec2(float(-0.5), 1);
	k = (h) * (vec2(s, 1.75));
	j = (vec4(3.0, 5.25, 1.375, 2.5) - vec4(t, -5.5, -3.0, 2.0));
	if (bool(8.0 + -7.25))
		if (vec3(-1, -1, 4).yzx == (vec3(-2.5, p, -1)))
			j = (vec4(10.0, 10.5, 3.5, -2) * vec4(0.25, s, 1.25, -0.25));
		else 
			ivec2(p * (float(-2.0)), ivec3(-1, 0, 0).xzy == ivec3(7.0, 7.0, 3.0) - ivec3(8.0, 7.0, 3));
	if ((2 <= int(true)))
	{
		u = vec4(int(-15.0), -1, int(v), 6) * vec4(float(-0.75), float(-1), int(false), float(p));
		u = u;
	}
	p = u.w;
	u = vec4(float(-2.5) * -1.0, 11 * int(1.0), (v), (0.5));
	j = j * vec4(-1, t, p, s) - r;
}
