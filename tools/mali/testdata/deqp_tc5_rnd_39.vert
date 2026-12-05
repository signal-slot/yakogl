attribute vec4 dEQP_Position;
attribute float a_e;
varying mediump float e;

void main()
{
	gl_Position = dEQP_Position;
	e = a_e;
}
