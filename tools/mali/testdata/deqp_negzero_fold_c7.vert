attribute vec4 dEQP_Position;
attribute float a;
varying float v;

void main()
{
	gl_Position = dEQP_Position;
	v = a < -1.5 * max(2.0, 3.0) ? 1.0 : 0.25;
}
