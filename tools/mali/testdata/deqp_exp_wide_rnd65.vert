attribute vec4 dEQP_Position;
attribute float a_a;
attribute float a_b;
attribute float a_e;
attribute float a_i;
attribute float a_n;
varying mediump float a;
varying mediump float b;
varying mediump float e;
varying mediump float i;
varying mediump float n;

void main()
{
	gl_Position = dEQP_Position;
	a = a_a;
	b = a_b;
	e = a_e;
	i = a_i;
	n = a_n;
}
