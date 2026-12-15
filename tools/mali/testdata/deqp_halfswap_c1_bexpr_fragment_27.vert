attribute vec4 dEQP_Position;
attribute float a_i;
attribute float a_f;
attribute float a_b;
attribute float a_e;
varying mediump float i;
varying mediump float f;
varying mediump float b;
varying mediump float e;

void main()
{
	gl_Position = dEQP_Position;
	i = a_i;
	f = a_f;
	b = a_b;
	e = a_e;
}
