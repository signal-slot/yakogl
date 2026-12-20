attribute vec4 dEQP_Position;
attribute float a_a;
attribute float a_c;
attribute float a_f;
varying mediump float a;
varying mediump float c;
varying mediump float f;

void main()
{
	gl_Position = dEQP_Position;
	a = a_a;
	c = a_c;
	f = a_f;
}
