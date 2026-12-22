precision mediump float;
varying mediump float a;
varying mediump float b;
const float c = (float(-6.75) - -6.5);

void main()
{
	gl_FragColor = vec4(0, c * b, a, 0);
}
