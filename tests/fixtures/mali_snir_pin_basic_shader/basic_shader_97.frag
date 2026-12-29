precision mediump float;
float d = (float(0.5));
const bool c = float(-1) + 0.001 >= float(2.75);
varying mediump float b;
varying mediump vec4 a;

void main()
{
	gl_FragColor = vec4(d, b, c, b) * a;
}
