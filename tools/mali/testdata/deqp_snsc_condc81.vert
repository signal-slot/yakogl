attribute vec4 dEQP_Position;
const float ac = float(8.5) - vec2(-7.25, 5).y;
const vec4 ab = (vec4(-7.75, 3.0, -6.5, 0)) - vec4(-6.25, -2.5, ac, -3.5).xwyz;
const int aa = int(float(2)) + ivec4(ac, -1, -6, -5).t;
int z = 6 * (int(true));
const bool y = (bvec2(false, 0.25)).y;
const bool x = 2 >= (aa);
attribute float w;
const int v = (ivec4(ac, true, 6, 5.0)).q;
varying mediump float k;
varying mediump float h;
varying mediump float d;
varying mediump vec4 b;
varying mediump vec4 a;
varying mediump float l;
varying mediump float r;

void main()
{
	gl_Position = dEQP_Position;
	k = (float(ac)) + (-3.5);
	h = (float(3));
	d = -4.0;
	b = (vec4(-9.5, v, 10, x) - vec4(-8.0, -2, 3.5, ac));
	a = ab * vec4(1.25, aa, -1.5, w);
	l = vec3(int(z), bool(y), float(x)).r;
	r = (vec4(w, v, d, 2.25)).a;
}
