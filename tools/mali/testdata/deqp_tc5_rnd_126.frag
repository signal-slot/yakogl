precision mediump float;
varying mediump float j;
varying mediump vec3 i;
varying mediump float h;
const int g = ivec2(2.0, -11).s * 1;
const int f = (int(-3.0)) + 4;
vec4 a = (vec4(f, 6.25, f, f)).gbar;
uniform samplerCube b;
const int c = int(g) - int(6.75) + (int(5.75));
int d = ivec3(bool(true), float(3.75), g).y;
int e = ivec2(bool(f), true).s;

void main()
{
	gl_FragColor = textureCube(b, vec3(-3, h, j) + i, vec4(h, g, f, true).s);
	a = textureCube(b, vec3(e, c, d), float(c)).yxwz;
}
