attribute vec4 dEQP_Position;
attribute float m;
varying mediump float f;

void main()
{
	gl_Position = dEQP_Position;
	f = m * float(0.25);
}
