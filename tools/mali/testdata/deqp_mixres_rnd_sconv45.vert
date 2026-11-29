attribute vec4 dEQP_Position;
attribute float a_b;
attribute float a_e;
attribute vec4 a_h;
attribute float a_m;
attribute vec4 a_n;
attribute float a_p;
varying mediump float b;
varying mediump float e;
varying mediump vec4 h;
varying mediump float m;
varying mediump vec4 n;
varying mediump float p;

void main()
{
	gl_Position = dEQP_Position;
	b = a_b;
	e = a_e;
	h = a_h;
	m = a_m;
	n = a_n;
	p = a_p;
}
