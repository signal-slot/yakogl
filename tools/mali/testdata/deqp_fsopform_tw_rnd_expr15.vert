attribute vec4 dEQP_Position;
attribute float a_b;
attribute float a_e;
attribute float a_f;
attribute float a_g;
attribute float a_n;
attribute vec4 a_p;
attribute float a_q;
varying mediump float b;
varying mediump float e;
varying mediump float f;
varying mediump float g;
varying mediump float n;
varying mediump vec4 p;
varying mediump float q;

void main()
{
	gl_Position = dEQP_Position;
	b = a_b;
	e = a_e;
	f = a_f;
	g = a_g;
	n = a_n;
	p = a_p;
	q = a_q;
}
