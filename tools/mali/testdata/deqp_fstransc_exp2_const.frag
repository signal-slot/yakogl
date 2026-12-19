precision mediump float;
varying mediump float c;
uniform mediump vec4 b;
const float a = exp2((-2.0));

void main()
{
	gl_FragColor = (vec4(-3, c, 0, -1.5)) + b * vec4(a, 1, -1, -2);
}
