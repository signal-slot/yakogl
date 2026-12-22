precision mediump float;
uniform sampler2D c;
varying mediump vec3 d;
const float e = (float(3.5) + float(-4));
varying mediump float f;
vec2 g = (vec2(e, true) - vec2(e, -4));
const vec2 h = vec2(4.75, e) + vec2(int(-4), 1.0);
varying mediump float i;
float j = h.x;
varying mediump vec2 k;
uniform samplerCube l;
uniform mediump int m;
const int n = ivec2(bool(1), true).t;
uniform mediump int o;
varying mediump float p;
varying mediump float q;

void main()
{
	j = (6.5) + q * -1.25;
	vec4 a = texture2DProj(c, vec3(10, int(p), m));
	vec4 b = textureCube(l, vec3(o, n, m));
	g = (k * vec2(j, i));
	g = vec2(11.0, -44) * h * (vec2(f, -0.5));
	gl_FragColor = texture2DProj(c, vec3(f, f, e) * d);
	a = (b).tqsp;
}
