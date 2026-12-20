attribute vec4 dEQP_Position;
attribute float a_d;
attribute float a_e;
attribute float a_m;
attribute float a_p;
varying mediump float d;
varying mediump float e;
varying mediump float m;
varying mediump float p;

void main()
{
	gl_Position = dEQP_Position;
	d = a_d;
	e = a_e;
	m = a_m;
	p = a_p;
}
