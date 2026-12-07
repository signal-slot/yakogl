attribute vec4 dEQP_Position;
attribute float a;
varying float v;

void main()
{
	gl_Position = dEQP_Position;
	if (a < -1.5 * float(2 + 1)) v = 1.0; else v = 0.25;
}
