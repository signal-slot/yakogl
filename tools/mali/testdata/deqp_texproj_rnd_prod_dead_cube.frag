precision mediump float;
uniform sampler2D p;
uniform sampler2D b;
varying mediump float c;
varying mediump vec2 d;
varying mediump vec4 e;
const ivec4 f = ivec4(9.75 + float(7), (true), int(true) - int(6.25), 2 * int(true));
const int g = f.a;
const int h = (int(8)) + -6;
varying mediump float i;
const int j = -7;
vec4 k = (vec4(-7.0, h, -3.0, 4.75)) * (vec4(true, -2, -0.5, -2.0));
uniform samplerCube l;
varying mediump float m;
varying mediump float n;

void main()
{
	gl_FragColor = texture2DProj(p, vec3(h, n, n) * vec3(n, n, -0.25));
	float o = float((float(-4.3)));
	k = (vec4(n, false, o, j)) - k;
	vec3(m, n, -3.0) * vec3(1.5, 1, -1) * vec3(-2.0, g, true).yzx + ((vec3(-5, m, o)));
	k = textureCube(l, vec3(i, c, n) - vec3(-9.75, 5, -5), m);
	vec4 a = vec4(float(j) * -5.5, i, int(h) + g, f.r);
	a = e;
	a = texture2D(b, d * d, float(c) + c);
}
