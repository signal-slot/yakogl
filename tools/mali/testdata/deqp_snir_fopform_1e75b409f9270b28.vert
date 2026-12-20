attribute vec4 dEQP_Position;
attribute float a_f;
varying mediump float f;

void main()
{
	gl_Position = dEQP_Position;
	f = a_f;
}
