precision mediump float;
uniform mediump int f;
varying mediump float e;
uniform samplerCube d;
const int a = int(ivec4(-2, -7.0, true, true).y);
const int b = int(-7.0);
const int c = ivec3(float(true), float(3.75), int(a)).r;

void main()
{
	gl_FragColor = textureCube(d, vec3(f, float(false), int(e)), (e));
	bvec3(int(-6.0) * c - (b), (false), int(-13.0) - a - a);
}
