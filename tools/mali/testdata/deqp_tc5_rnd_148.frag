precision mediump float;
uniform sampler2D a;
varying mediump vec2 b;
const bool c = bvec3(true, false, 1.0).xyz.g;
varying mediump float d;
uniform samplerCube e;
varying mediump float f;
vec3 g = ((vec3(7, 2, 1.875)));
vec4 j = (vec4(-7.0, 8, 11.5, -4.0).abgr);
varying mediump vec4 k;
const int l = int(14.0) + -8 - 7;
varying mediump float m;

void main()
{
	g = g * (vec3(0, -1.75, true));
	vec4 i = vec4(int(-8), int(18.0), m, float(-16.15)).rabg;
	gl_FragColor = (vec4(float(m), int(6), f, float(-3)));
	j = (j).zxwy;
	j = vec4(-6.875, c, 1.5, d) * vec4(m, f, 1.75, l) + (j);
	j = (k);
	vec4 h = i;
	gl_FragColor = (h) + gl_FragColor;
	gl_FragColor = textureCube(e, g, float(f) - float(c));
	gl_FragColor = texture2D(a, vec2(d, c) * b);
}
