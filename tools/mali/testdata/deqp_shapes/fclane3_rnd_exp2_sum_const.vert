attribute vec4 dEQP_Position;
attribute vec4 a_b;
attribute float a_a;
varying mediump vec4 b;
varying mediump float a;

void main()
{
	gl_Position = dEQP_Position;
	b = a_b;
	a = a_a;
}
