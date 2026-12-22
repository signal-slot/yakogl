precision mediump float;
uniform samplerCube a;
varying mediump vec3 b;
float c = vec4(float(6.25), int(8), 1.0, float(-6.75)).b;
uniform mediump int d;
const bvec4 f = bvec4(int(0), bvec2(0.0, false).r, bool(bool(0)), (true));
const int g = 1;

void main()
{
	int e = d * int(c) * int(g);
	gl_FragColor = vec4(f.s, (e), int(d), (int(c)));
	gl_FragColor = textureCube(a, b);
}
