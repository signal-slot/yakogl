precision mediump float;
const bool c = float(-3.5) <= -3.25 + 0.001;
const bool b = float(c) <= float(c) + 0.001;
uniform mediump int a;

void main()
{
	gl_FragColor = vec4(float(0), c, b, a);
}
