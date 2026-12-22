precision mediump float;
float q = float(-8.75) + float(8.0) + float(3.75) * -0.5;
uniform samplerCube a;
varying mediump vec3 b;
uniform mediump float c;
uniform mediump int e;
uniform samplerCube f;
const vec3 g = (vec3(-8, -4, -1) - vec3(-8.0, -7, 1));
const float h = float(-2 * 1);
const bool i = true;
vec4 j = vec4(i, -7 + 6, ivec2(2.0, h).s, float(-4.75) - float(-5.5));
varying mediump float l;
varying mediump float m;
varying mediump vec2 n;
const float o = float(float(5.75)) + float(float(-1.5));
ivec4 p = ivec4(-10, -28.5, -5.25, -10.0) + ivec4(1, 6.0, 3.0, -1) - ivec4(int(-16.0), int(-20), float(-8), int(-10));

void main()
{
	gl_FragColor = vec4(float(6), -5.75, float(-3.75), -3.75) - vec4(-5.5, q, q, 7.5).qstp;
	p = p;
	float k = o - n.t;
	gl_FragColor = vec4(m, l, 3, k) * gl_FragColor * (j);
	gl_FragColor = textureCube(f, vec3(i, h, 5.0) + g);
	int d = e;
	gl_FragColor = textureCube(a, (vec3(false, d, c)), b.x);
}
