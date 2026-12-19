precision mediump float;
varying mediump vec4 c;
const float b = log(float(49) - float(4.875));
varying mediump float a;

void main()
{
	gl_FragColor = exp(c - vec4(-4, b, a, -4));
}
