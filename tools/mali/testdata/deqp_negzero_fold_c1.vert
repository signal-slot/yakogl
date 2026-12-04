attribute vec4 dEQP_Position;
attribute float a;
varying float v;

void main()
{
	gl_Position = dEQP_Position;
	v = a < -1.5 * float(2 + 1) ? 1.0 : 0.25;
}
