attribute vec4 dEQP_Position;
attribute float a_b;
attribute float a_l;
attribute float a_n;
attribute float a_q;
varying mediump float b;
varying mediump float l;
varying mediump float n;
varying mediump float q;

void main()
{
	gl_Position = dEQP_Position;
	b = a_b;
	l = a_l;
	n = a_n;
	q = a_q;
}
