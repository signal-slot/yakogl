precision mediump float;
ivec4 a = (ivec4(true, 10.0, -5.0, 5) + ivec4(5, 4.5, true, -2.0));
int b = (int(8) + int(-2));
uniform mediump int c;
varying mediump float d;
const bvec4 e = (bvec4(1.0, bool(false), bool(0), true));
const float f = -5.5;
vec4 g = vec4(int(-8), 5.0, -0.5, float(6.0)) - (vec4(-8.25, 5.0, -0.5, 6));
varying mediump vec4 h;
varying mediump float i;
ivec2 j = (ivec2(true, -3) + ivec2(true, 5.0));
uniform mediump int k;
const float n = (float(1)) * float(float(2.0));

void main()
{
	gl_FragColor = vec4((false), float(7) + float(-6.5), (float(0)), 3.25 - float(2.75));
	if ((float(7.25)) < float(b))
	{
		vec2(vec4(f, false, 0.5, true).z, float(n) + float(-1.5)) != vec2(2, 1) * vec2(0.25, -1.0) * vec3(n, 1, i).gb;
		gl_FragColor = g.bagr;
		float m = float(float(-1.5) + -1.0);
		ivec2 l = ivec2(30.0, n) + ivec2(-8, m) - (ivec2(6, 2));
		j = l + ivec2(-1, int(5.75));
	}
	{
		b = ((k));
	}
	if (int(0.75) * 1 > j.t)
		if ((i) > 3.0)
			g = h;
		else 
			gl_FragColor = vec4(c, float(-4), float(1.5), float(f)) - vec4(c, float(-4.0), 1, -6);
	else if ((e).y)
		a = ivec4(d, -8.0, c, b).brga + a.agrb;
}
