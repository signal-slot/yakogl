precision mediump float;
const float a = (0.5);

void main()
{
	gl_FragColor = vec4(-1, a, 5.0, 2.5) - vec4(-2, a, 5.0, 2.5);
}
