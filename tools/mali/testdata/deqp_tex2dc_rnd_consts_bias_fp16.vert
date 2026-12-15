attribute vec4 dEQP_Position;
attribute float a_b;
attribute vec4 a_e;
varying mediump float b;
varying mediump vec4 e;

void main()
{
	gl_Position = dEQP_Position;
	b = a_b;
	e = a_e;
}
