precision mediump float;
uniform samplerCube a;
varying mediump float b;
const int c = int(13.0 * -0.25);
uniform mediump int d;

void main()
{
	gl_FragColor = textureCube(a, vec3(int(d), c, float(b)));
}
