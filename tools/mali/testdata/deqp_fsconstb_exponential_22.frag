precision mediump float;
const int c = int(float(6.0)) + (-8);
const int b = -5;
const int a = (ivec3(-4.0, 5, true)).t;

void main()
{
	gl_FragColor = sqrt(vec4(c, -4.5, -5.5, b) + vec4(2.5, a, 6.25, 5.5));
}
