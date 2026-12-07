attribute vec4 dEQP_Position;
attribute float a;
varying float v;
const int k = 3 * 2;
void main()
{
	gl_Position = dEQP_Position;
	v = a < -0.5 * float(k) ? 1.0 : 0.25;
}
