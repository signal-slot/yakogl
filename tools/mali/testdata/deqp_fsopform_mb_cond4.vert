attribute vec4 dEQP_Position;
attribute float a_e;
attribute vec4 a_a;
varying mediump float e;
varying mediump vec4 a;

void main()
{
	gl_Position = dEQP_Position;
	e = a_e;
	a = a_a;
}
