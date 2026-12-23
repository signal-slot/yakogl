attribute vec4 dEQP_Position;
attribute float q;
const int r = int(-4.0) - 5 - int(float(-2));
const float s = vec4(r, true, 0.75, true).b + (float(-5.5));
const bool t = bool(-2 >= int(r));
attribute float u;
uniform mediump int w;
int x = 1 - r;
const int y = -20;
const int z = (ivec4(-12.0, s, s, t).x);
attribute float aa;
ivec3 ab = (ivec4(true, s, s, t)).agb;
const bool ac = (-1.0) <= vec2(3, y).r + 0.001;
attribute float ad;
const bool ae = (int(7)) > (int(3.0));
varying mediump vec2 l;
varying mediump vec2 k;
varying mediump float h;
varying mediump float g;
varying mediump float m;

void main()
{
	gl_Position = dEQP_Position;
	l = vec2(float(-5.5), -10.5) * vec3(2.0, 1.0, q).st;
	k = vec4(q, true, float(ac), int(x)).ba;
	h = float(ivec3(ac, ad, w).g);
	g = u;
	m = (6.0);
	if (bool(w))
		ab = (ivec3(ae, 9, ad) * ivec3(1, ac, true));
	else if ((abs(aa + q - (-4.0 + q)) < 0.001) == true)
		l = vec2(z + 2, y + int(x));
	int v = w - int(r) * 1;
	if ((vec2(v, u)) != vec3(h, t, 7.25).ps)
		vec3(r, s, r).t + (float(q)) < (vec2(q, false)).x;
}
