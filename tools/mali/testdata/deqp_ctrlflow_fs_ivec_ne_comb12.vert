attribute vec4 dEQP_Position;
const vec4 o = (vec4(-1, -0.5, -0.5, 1) * vec4(-1, 1.0, true, 0.5));
const float p = (0.5);
const float q = vec2(-0.5, 11).r * vec4(-13, 1, 1, 2).g;
const float s = float(bvec3(false, 0, 1.0).b);
const bool t = vec2(-13, 2.0).g > float(7.25) - s;
uniform mediump int u;
vec3 v = vec3(-2, -3, 4).spt - vec4(-3, -3, 3.0, t).spt;
attribute float w;
varying mediump vec3 b;
varying mediump vec4 i;

void main()
{
	gl_Position = dEQP_Position;
	b = vec3(float(0.25), 0.25, t) * (v);
	i = vec4(0.5, 0, float(0), int(p) >= int(u));
	bvec3 r = (bvec3(s, 1, true)).bgr;
	int x = 2;
	if (vec4(u, x, w, 7).yzxw == (vec4(w, w, x, w)))
		v = v;
	else 
		r = bvec3((u), t, bool(s));
	(vec4(1, q, -0.5, p)) == o;
}
