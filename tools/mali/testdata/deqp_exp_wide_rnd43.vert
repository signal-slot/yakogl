attribute vec4 dEQP_Position;
attribute float a_e;
attribute float a_g;
attribute float a_l;
attribute float a_q;
varying mediump float e;
varying mediump float g;
varying mediump float l;
varying mediump float q;

void main()
{
	gl_Position = dEQP_Position;
	e = a_e;
	g = a_g;
	l = a_l;
	q = a_q;
}
