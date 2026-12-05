attribute vec4 dEQP_Position;
attribute float a_f;
attribute float a_e;
varying mediump float f;
varying mediump float e;

void main()
{
	gl_Position = dEQP_Position;
	f = a_f;
	e = a_e;
}
