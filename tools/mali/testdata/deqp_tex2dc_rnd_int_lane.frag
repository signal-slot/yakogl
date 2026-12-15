precision mediump float;
uniform sampler2D l;
uniform samplerCube b;
varying mediump vec3 c;
uniform mediump int d;
varying mediump float e;
uniform samplerCube f;
const bool g = (bvec4(0.0, true, true, 0).y);
uniform mediump vec3 h;
int j = ivec2(float(g), int(4.75)).x;
const ivec3 k = ivec4(3, 4.0, 14, 2).pqts.sqp;

void main()
{
	gl_FragColor = texture2D(l, (vec2(e, d)), vec4(true, true, e, j).w);
	int i = k.p;
	i = int((float(j)));
	vec4 a = textureCube(b, vec3(-3.75, g, i)) + textureCube(f, h, float(g));
	a = textureCube(b, vec3(e, d, -9) - c);
}
