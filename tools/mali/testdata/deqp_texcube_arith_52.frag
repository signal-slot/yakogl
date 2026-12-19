precision mediump float;
uniform samplerCube a;
varying mediump float b;
const bool c = bool((bool(0)));
const int e = ((int(-2.0)));
varying mediump vec3 f;
bool g = bvec2(float(0.0), c).s;
const bvec3 h = (bvec3(float(1), true, 1));

void main()
{
	g = h.y;
	float d = b;
	gl_FragColor = textureCube(a, f * vec3(e, d, c), (b));
}
