precision mediump float;
uniform samplerCube a;
uniform mediump vec3 b;
varying mediump vec3 c;

void main()
{
	gl_FragColor = textureCube(a, c - b);
}
