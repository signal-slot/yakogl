attribute vec4 dEQP_Position;
attribute vec4 a_m;
attribute float a_f;
attribute float a_e;
attribute float a_a;
attribute float a_q;
varying mediump vec4 m;
varying mediump float f;
varying mediump float e;
varying mediump float a;
varying mediump float q;

void main()
{
	gl_Position = dEQP_Position;
	m = a_m;
	f = a_f;
	e = a_e;
	a = a_a;
	q = a_q;
}
