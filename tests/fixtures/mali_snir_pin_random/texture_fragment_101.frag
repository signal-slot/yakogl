precision mediump float;
uniform sampler2D a;
const int b = ivec4(true, true, -8.75, 10.0).sqt.x;

void main()
{
	gl_FragColor = texture2D(a, (vec2(9.25, b)));
}
