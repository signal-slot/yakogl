attribute vec4 dEQP_Position;
attribute float a_d;
attribute float a_e;
attribute float a_l;
attribute float a_m;
attribute float a_n;
varying mediump float d;
varying mediump float e;
varying mediump float l;
varying mediump float m;
varying mediump float n;

void main()
{
	gl_Position = dEQP_Position;
	d = a_d;
	e = a_e;
	l = a_l;
	m = a_m;
	n = a_n;
}
