attribute vec4 dEQP_Position;
attribute float a_q;
attribute vec4 a_b;
varying mediump float q;
varying mediump vec4 b;

void main()
{
	gl_Position = dEQP_Position;
	q = a_q;
	b = a_b;
}
