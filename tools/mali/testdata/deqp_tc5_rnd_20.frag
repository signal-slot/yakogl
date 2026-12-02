precision mediump float;
vec3 c = vec3(-2, -2, -17) * vec3(1.5, -1.75, 0.25) + vec3(true, -2.0, 3).pts;
varying mediump float b;
uniform samplerCube a;

void main()
{
	gl_FragColor = textureCube(a, c, float(b));
}
