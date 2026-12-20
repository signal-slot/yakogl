precision mediump float;
uniform samplerCube a;
int b = ivec3(float(-9.75), int(-0.25), bool(true)).r;
varying mediump float c;
float d = vec2(false, -2.5).y + -20.0 * float(0.25);

void main()
{
	gl_FragColor = textureCube(a, vec3(d, -3.25, -9.0) - vec3(d, c, b));
	gl_FragColor = gl_FragColor;
}
