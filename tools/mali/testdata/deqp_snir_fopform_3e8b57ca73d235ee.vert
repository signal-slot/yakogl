attribute vec4 dEQP_Position;
attribute float a_c;
attribute float a_d;
attribute float a_e;
attribute float a_m;
attribute vec4 a_q;
varying mediump float c;
varying mediump float d;
varying mediump float e;
varying mediump float m;
varying mediump vec4 q;

void main()
{
	gl_Position = dEQP_Position;
	c = a_c;
	d = a_d;
	e = a_e;
	m = a_m;
	q = a_q;
}
