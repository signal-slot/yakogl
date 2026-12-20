attribute vec4 dEQP_Position;
attribute float a_d;
attribute float a_f;
attribute vec4 a_n;
attribute float a_q;
attribute float a_p;
varying mediump float d;
varying mediump float f;
varying mediump vec4 n;
varying mediump float q;
varying mediump float p;

void main()
{
	gl_Position = dEQP_Position;
	d = a_d;
	f = a_f;
	n = a_n;
	q = a_q;
	p = a_p;
}
