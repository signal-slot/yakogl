attribute vec4 dEQP_Position;
attribute float a;
varying float v;
const float t = sign(2.0);
void main()
{
	gl_Position = dEQP_Position;
	v = a < -0.5 * t ? 1.0 : 0.25;
}
