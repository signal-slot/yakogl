precision mediump float;
varying mediump vec4 p;
const int a = int((float(-1.0)));
varying mediump vec4 b;
varying mediump float c;
const bool d = (ivec4(0, a, -4.0, 1)) != ivec4(-2, float(false), -4.0, bool(1.0));
const int e = (-3);
uniform mediump float f;
const bool g = vec4(a, e, -0.25, 2).q > 5.75 + -6.5;
varying mediump float h;
const float i = float(e);
const bool j = -6 - int(e) < ivec2(e, i).x;
varying mediump vec2 k;
uniform mediump vec2 l;
const bool m = true;
vec3 n = vec3(float(3.125), float(3.125), int(7.0)) * (vec3(-2, -1.5, -0.5));
vec3 o = vec3(int(-4) * 1, ivec3(true, g, -5.0).p, -4.5);

void main()
{
	gl_FragColor = p;
	if (o - n != vec3(e, m, -1).yxz)
		gl_FragColor = vec4(float(float(0)), true, l == k, g);
	if (j)
		if (int(i) - int(-7) >= int(4.0))
			gl_FragColor = vec4((h), float(g) + 0.001 >= f, vec3(e, d, c).b, 1);
		else 
			gl_FragColor = b * vec4(a, int(-2), true, 0);
}
